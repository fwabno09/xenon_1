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
//!   the fixture) are ignored, and a non-scheme, non-picture fill
//!   (`a:srgbClr`, `a:gradFill`, ...) resolves to `None` — absent, never
//!   fabricated.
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
//! - **Text**: plain per-run text + directly-authored `a:rPr@sz`,
//!   painted by [`crate::render`]'s diagram paint additions into the
//!   layout engine's own `dsp:txXfrm` text rectangle
//!   ([`ResolvedDiagramShape::text_box_emu`]), anchored by that body's
//!   own `a:bodyPr@anchor`/`@lIns`/`@tIns`/`@rIns`/`@bIns`
//!   ([`ResolvedDiagramShape::text_insets`]) and aligned by each
//!   paragraph's own `a:pPr@algn` ([`DiagramParagraph::align`]) — every
//!   one of which PowerPoint authors explicitly on every `dsp:sp` it
//!   generates. Still narrow, and deliberately so: no wrapping
//!   (`a:bodyPr@wrap="square"` is not honored, one line per paragraph),
//!   no `a:pPr/a:lnSpc`, no `a:rPr@b`/`@i`/`a:latin`, and no
//!   `dsp:txXfrm@rot` counter-rotation. Character color **does** resolve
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

use xenon_layout::affine::normalize_rot_60k;
use xenon_layout::color::ResolvedColor;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{AlignKind, AnchorKind, PctOrPts, ShapeNode, ShapeTree};
use xenon_raster::scene::PathKind;
use xenon_xml::emit::{Anchor, UnknownBag};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::image::resolve_embed_bytes;
use crate::shape_kind::{
    preset_name_kind, preset_text_rect_insets_emu, slide_diagram_frames, PresetTextRect,
};
use crate::table::CellTextDirection;
use crate::text::{
    TextInsets, DEFAULT_INSET_B_EMU, DEFAULT_INSET_L_EMU, DEFAULT_INSET_R_EMU, DEFAULT_INSET_T_EMU,
};
use crate::theme::{
    grad_fill_from_span, resolve_gradient_fill, resolve_shape_effect_shadow_full, ClrMap,
    ColorScheme, GradientFill, ResolvedGradient, ResolvedOuterShadow,
};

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
    /// `dsp:spPr/a:xfrm@rot`, normalized to `[0, 21_600_000)` through the
    /// same [`xenon_layout::affine::normalize_rot_60k`] an ordinary
    /// `p:sp`'s own `a:xfrm@rot` already goes through; `0` when absent.
    /// Rotation is about the **center** of this shape's own `off`/`ext`
    /// box, exactly as for an ordinary shape — see
    /// [`xenon_layout::affine::shape_local_transform`], which the caller
    /// uses verbatim rather than composing its own matrix.
    pub rot_60kdeg: i64,
    /// `dsp:spPr/a:xfrm@flipH`, `false` when absent or unparseable.
    pub flip_h: bool,
    /// `dsp:spPr/a:xfrm@flipV`, `false` when absent or unparseable.
    pub flip_v: bool,
    /// `dsp:spPr/a:prstGeom@prst` mapped through the one shared preset
    /// table ([`crate::shape_kind::preset_name_kind`]), with that
    /// element's own `a:avLst` guides -- see
    /// [`RawDspShape::prst_geom_span`] for why reading them is not
    /// optional. Passing `""` here was a disclosed narrowing until
    /// `poi_customGeo` slide13 measured what it cost.
    /// [`PathKind::Rect`] when the geometry is absent/unrecognized, the
    /// same honest default as everywhere else.
    pub kind: PathKind,
    /// Vertices for a shape whose geometry this engine synthesizes
    /// rather than reads (`BracketList+Icon`'s `leftBrace`).
    ///
    /// `PathKind::CustomPolygon` carries only an `ObjectId` into a
    /// `(ObjectId, CustomPath)` side table, and the diagram layout runs
    /// before any id is minted -- so the path rides here and
    /// `crate::render::diagram_paint_additions` registers it against
    /// the id it creates, rewriting `kind` to reference it. `None` for
    /// every shape read out of a drawing part.
    pub custom_path: Option<xenon_raster::scene::CustomPath>,
    /// `dsp:spPr/a:solidFill/a:schemeClr@val`, resolved; `None` for an
    /// absent/non-scheme/unresolvable fill (paints nothing) **and** for a
    /// shape whose direct fill is [`Self::fill_image_bytes`] instead (the
    /// two are mutually exclusive per ECMA's `EG_FillProperties` choice
    /// group — a real fixture `dsp:sp` authors at most one of `spPr`'s
    /// `a:solidFill`/`a:blipFill`/... direct children).
    pub fill: Option<ResolvedColor>,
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
    /// `dsp:spPr/a:gradFill`, fully resolved through the **same**
    /// [`crate::theme::resolve_gradient_fill`] an ordinary `p:sp`'s own
    /// direct `a:gradFill` already resolves through. `None` for a shape
    /// with no direct `a:gradFill`, or one this engine's disclosed
    /// linear-only gradient scope does not cover (`a:path` shade, fewer
    /// than two stops, an unresolvable stop color) — the same "absent,
    /// never fabricated" posture as [`Self::fill`].
    ///
    /// Mutually exclusive with [`Self::fill`] and [`Self::fill_image_bytes`]
    /// per ECMA's `EG_FillProperties` choice group: a `dsp:sp` authors at
    /// most one of `a:solidFill`/`a:blipFill`/`a:gradFill` directly under
    /// `dsp:spPr`, which is exactly why a gradient-filled `dsp:sp`
    /// previously resolved **no fill at all** and painted nothing.
    pub gradient: Option<ResolvedGradient>,
    /// `dsp:spPr/a:ln/a:solidFill/a:schemeClr@val`, resolved; `None`
    /// paints no stroke (the raster default-hairline mechanism only
    /// engages for shapes with a stroke color entry).
    pub line: Option<ResolvedColor>,
    /// The stroke's own width in EMU, or `None` for the raster's default
    /// hairline.
    ///
    /// **Both paths resolve one now.** The drawing-part path reads
    /// `dsp:spPr/a:ln@w` directly, off the same `a:ln` its stroke colour
    /// already comes from; [`crate::diagram_layout`] resolves one from
    /// the style label's own `a:lnRef@idx` through the theme's
    /// `a:lnStyleLst`, the same two-step every `p:style/a:lnRef` takes.
    ///
    /// It is load-bearing on both. A centred 2pt stroke eats 1.33 device
    /// px off each edge of the shape it outlines, which on
    /// `lo_sd_vertical-bracket-list`'s white-outlined band is the whole
    /// difference between its measured rectangle and PowerPoint's. On
    /// the drawing-part side, `poi_customGeo.pptx` slide13's SmartArt
    /// bands each author `<a:ln w="38100">` in `lt1` -- a 4px white ring
    /// PowerPoint's own export draws between the band's fill and its drop
    /// shadow, and which this engine drew as a hairline, so its fill ran
    /// 4px wider on every edge and straight into the shadow.
    ///
    /// 164 of this corpus' 221 diagram-drawing strokes are in that one
    /// deck; the authored widths across all ten decks that have any are
    /// 9525 (163), 38100 (21), 12700 (17), 25400 (12), 55000 (8) and
    /// 15875 (5) EMU.
    pub line_width_emu: Option<i64>,
    /// This shape's own `a:effectLst/a:outerShdw`, fully resolved
    /// ([`outer_shadow_in_diagram_sp_pr`]) — read off `dsp:spPr` on the
    /// drawing-part path and off the `dgm:pt`'s own `dgm:spPr` on the
    /// layout-synthesis path ([`crate::diagram_layout`]), which are the
    /// same DrawingML `CT_ShapeProperties` element under two namespaces.
    ///
    /// **Diagram shapes really do author this, and it is not decorative**:
    /// every one of `lo_sd_fill-color-list.pptx`'s six column bands
    /// carries `<a:outerShdw blurRad="50800" dist="38100" dir="2700000"
    /// algn="tl" rotWithShape="0"><a:prstClr val="black"><a:alpha
    /// val="40000"/></a:prstClr></a:outerShdw>` on its own `dgm:spPr`, and
    /// PowerPoint's own export of that slide puts a seven-pixel grey ramp
    /// down the right edge and along the bottom of every column
    /// (`real_world_lo_sd_fill_color_list_paints_the_dgm_pt_outer_shadow`
    /// pins that ramp). `lo_sd_bnc862510_5.pptx` authors the same element
    /// on each of its three `dsp:sp` instead, one namespace over
    /// (`real_world_lo_sd_bnc862510_5_paints_its_dsp_sp_outer_shadow`),
    /// and `lo_sd_tdf125551.pptx` on fifteen across four drawing parts.
    ///
    /// `None` for a shape with no `a:effectLst` at all, an effect list
    /// with no `a:outerShdw` (**including the schema-legal empty
    /// `<a:effectLst/>`, a real "no effects" declaration** — four of this
    /// corpus's diagram drawing parts author exactly that and must keep
    /// painting no shadow), or an unresolvable shadow color: absent,
    /// never fabricated, the same posture as [`Self::fill`].
    ///
    /// **Disclosed gap: no `a:effectRef` tier.** A diagram shape whose
    /// only effect authoring is its `dsp:style`/`quickStyle1.xml`
    /// `a:effectRef` into the theme's `a:effectStyleLst` resolves nothing
    /// here. Every `a:effectRef` in every diagram quick-style part in this
    /// corpus is `idx="0"` (ECMA's own "no effect" slot) except
    /// `lo_sd_bnc862510_5`'s, whose shapes author a direct `a:effectLst`
    /// that would suppress the ref anyway — so wiring the tier would move
    /// no pixel on any fixture here, and it stays unwired rather than
    /// becoming an unverifiable path.
    pub shadow: Option<ResolvedOuterShadow>,
    /// How the shape is lit: its own `dsp:spPr/a:scene3d` and `a:sp3d` ([`crate::theme::shape3d_from_markup`]). SmartArt's "3-D" quick styles are these:
    /// `poi_customGeo` slide 47's header boxes are `translucentPowder` under the `chilly` rig with a `softRound` bevel.
    pub shape3d: Option<xenon_raster::light3d::Shape3dPaint>,
    /// `dsp:style/a:fontRef/a:schemeClr@val`, resolved; `None` when the
    /// shape has no `dsp:style`, no `a:fontRef`, a non-scheme color, or
    /// an unresolvable scheme slot — the caller falls back to plain
    /// black in that case (an honest engine default, not a fabricated
    /// theme color), same posture as [`Self::fill`]/[`Self::line`].
    pub text_color: Option<ResolvedColor>,
    /// `dsp:txXfrm/a:off`+`a:ext` — the **text** rectangle, in the same
    /// frame-relative EMU space as [`Self::off_emu`]/[`Self::ext_emu`],
    /// verbatim. This is emphatically **not** the shape's own box: the
    /// SmartArt layout engine writes `dsp:txXfrm` precisely so a consumer
    /// need not re-derive a preset's text rectangle, and on real fixtures
    /// it is a genuinely different rectangle — on `poi_smartart-simple`'s
    /// four-ellipse Venn it is a 375920x155067 band in the *upper third*
    /// of one 488696-square ellipse and a 187960x375920 band in the
    /// *right half* of the next, matching where PowerPoint's own export
    /// paints each label. `None` for a `dsp:sp` with no `dsp:txXfrm` (and
    /// for every shape the layout-definition fallback synthesizes, which
    /// has no drawing part to read one from), where the shape's own box
    /// is the text box — the caller's `unwrap_or` and the pre-existing
    /// behavior.
    ///
    /// A `dsp:txXfrm@rot` (authored on rotated-text layouts, e.g.
    /// `poi_smartart-rotated-text`'s hexagons, which counter-rotate their
    /// labels back to upright) is **not** read: this slice places text in
    /// the rectangle but still paints it at the shape's own rotation, a
    /// disclosed narrowing, not a silent gap. Every `dsp:txXfrm` on that
    /// fixture is exactly concentric with its own shape, so treating the
    /// offset as an un-rotated local-space delta is exact there
    /// regardless.
    pub text_box_emu: Option<((i64, i64), (i64, i64))>,
    /// `dsp:txBody/a:bodyPr`'s own `@lIns`/`@tIns`/`@rIns`/`@bIns` and
    /// `@anchor`, each falling back to the same ECMA default an ordinary
    /// `p:sp`'s `a:bodyPr` falls back to ([`TextInsets::default`]).
    ///
    /// PowerPoint authors all five on every `dsp:sp` it generates, and
    /// they are **not** the ECMA defaults: the diagram layout's own
    /// `lMarg`/`rMarg`/`tMarg`/`bMarg` constraints are baked into them
    /// (`lo_oox_smartart-groupshape` carries `lIns="247650"`, exactly the
    /// `0.3 * primFontSz` its `layout1.xml` asks for at 65pt), and
    /// `anchor="ctr"` is what the `tx` algorithm emits by default —
    /// which is why diagram text belongs centered in its box rather than
    /// flush to the corner.
    ///
    /// [`TextInsets::line_spacing_pct1000`] is left at 100%: a
    /// `dsp:txBody`'s own `a:pPr/a:lnSpc` is not read in this slice.
    pub text_insets: TextInsets,
    /// `dsp:txXfrm@rot` when authored, `None` when not -- and the two
    /// cases mean different things, which is why this is an `Option`
    /// and not a `0`.
    ///
    /// A `dsp:txXfrm` names the text rectangle in the DIAGRAM's own
    /// frame, axis-aligned, and its `@rot` is the turn applied on top
    /// of the shape's own `a:xfrm@rot` -- a counter-rotation, in all 20
    /// cases this corpus carries. `poi_60810.pptx`'s `drawing3.xml` is
    /// what pins the frame as the diagram's and not the shape's: its
    /// `dsp:sp` is a tall 785812 x 5899451 box turned 90 degrees, and
    /// the `dsp:txXfrm` beside it is 5861091 x 709092 at the x of that
    /// TURNED box's own left edge -- already expressed in the turned
    /// result, with `rot="-5400000"` cancelling the shape's own turn so
    /// the label reads across it.
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` is the same
    /// story at 180 + 180 degrees: PowerPoint's own export sets those
    /// four labels upright, and this engine set them upside down.
    ///
    /// Absent means the text simply rides the shape's own transform,
    /// which is the pre-existing behaviour and what an unturned
    /// `dsp:sp` -- the overwhelming majority -- wants.
    pub text_box_rot_60kdeg: Option<i64>,
    /// `dsp:txBody/a:bodyPr@vert` -- the quarter turn this shape's own
    /// text takes inside its box, `Horz` when absent.
    ///
    /// 88 `dsp:sp` text bodies in this corpus author `vert="vert270"`
    /// (against 157 explicit `horz`), and they are the narrow spine
    /// labels a SmartArt hierarchy turns on their side -- read
    /// horizontally they overflow their own box and overprint the
    /// neighbouring one. The turn is applied the way [`crate::table`]'s
    /// own `a:tcPr@vert` cells already apply it (one extra text-only
    /// shape, axes swapped and spun about the text box's own centre --
    /// see [`crate::render::diagram_paint_additions`]), which is why
    /// this reuses that module's own direction type rather than
    /// declaring a second one.
    pub text_vert: CellTextDirection,
    /// `dsp:txBody/a:p*`, each paragraph its own alignment plus its own
    /// `a:r*` runs, document order — same shape as
    /// [`crate::table::RawTableCell::paragraphs`].
    pub paragraphs: Vec<DiagramParagraph>,
    /// The theme typeface this shape's text is set in: `dsp:style/a:fontRef@idx` (`minor` or `major`) looked up in the deck's
    /// font scheme, or `None` (no `fontRef`, `none`, no theme). It names the AUTHORED face, which is what PowerPoint's
    /// hinting of the glyphs is a property of (`crate::glyph_zones::typeface_glyph_zones`); the glyphs themselves are still the
    /// bundled Carlito this path has always shaped with.
    pub text_typeface: Option<String>,
}

/// One `a:p` of a `dsp:txBody` — its resolved horizontal alignment plus
/// its runs. Split out from a bare `Vec<DiagramRun>` once alignment
/// became per-paragraph data: a real `dsp:drawing` authors a *different*
/// `a:pPr@algn` per paragraph (`poi_smartart-simple` carries `ctr`, `l`
/// and `r` on three sibling ellipses of one diagram), so alignment
/// cannot live on the shape.
impl ResolvedDiagramShape {
    /// Does this shape's text need a frame of its own, rather than
    /// riding the shape's?
    ///
    /// True exactly when the text's own turn differs from the shape's:
    /// an authored [`Self::text_box_rot_60kdeg`] (which composes with
    /// the shape's own `a:xfrm@rot`, usually cancelling it), or a
    /// turned [`Self::text_vert`]. A run's pen-space frame is its
    /// shape's own box, so neither can be expressed as an offset inside
    /// the shape -- see [`crate::render::diagram_paint_additions`],
    /// which builds that frame, and the diagram glyph-run pass beside
    /// it, which lays out inside it.
    #[must_use]
    pub fn paints_text_in_its_own_frame(&self) -> bool {
        self.text_box_rot_60kdeg.is_some() || self.text_vert.is_rotated()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramParagraph {
    /// `a:pPr@algn`, or the producer's own default for an absent one —
    /// ECMA's `l` for a `dsp:drawing` paragraph (PowerPoint authors
    /// `@algn` explicitly on every one it generates), and the `tx`
    /// algorithm's own `ctr` for a paragraph the layout-definition
    /// fallback synthesizes (see [`crate::diagram_layout`]).
    pub align: AlignKind,
    /// `a:pPr/a:lnSpc/a:spcPct@val` in Pct1000 (100_000 = single), or
    /// the producer's own default for an absent one.
    ///
    /// **Every single `a:pPr` in every SmartArt drawing part in this
    /// repo's corpus authors `<a:lnSpc><a:spcPct val="90000"/>` --- 29 of
    /// 29, across five decks --- so 90% is what PowerPoint's own diagram
    /// engine emits, not an occasional authoring choice.** It is
    /// load-bearing for placement: a `ctr`-anchored line box is centered
    /// at its own *scaled* height, so ignoring it painted a 65pt diagram
    /// label a measured 5px low on both `lo_oox_smartart-groupshape` and
    /// `lo_sd_table-list` (see [`crate::render::
    /// diagram_shape_glyph_runs`] for the model and the measurements).
    pub line_spacing_pct1000: i64,
    /// `a:pPr/a:lnSpc/a:spcPts@val` -- an EXACT line height, in hundredths of a point -- or `None` for a percentage (or no
    /// `a:lnSpc` at all). PowerPoint steps the lines of such a paragraph by exactly that height whatever the type's own box is:
    /// `poi_customGeo` slide 10's 18 pt labels author `spcPts val="2100"` and the export's lines are 21.0 pt apart where the
    /// natural 18 pt line (and so the percentage this field replaces) is 21.97.
    pub line_spacing_exact_pts100: Option<i64>,
    /// This paragraph's own `a:r*` runs, document order.
    pub runs: Vec<DiagramRun>,
    /// `a:pPr/a:spcBef` and `a:pPr/a:spcAft` — the gap *between*
    /// paragraphs, distinct from [`Self::line_spacing_pct1000`]'s
    /// within-paragraph pitch. `None` when the paragraph authors none,
    /// never fabricated.
    ///
    /// PowerPoint's diagram engine authors both on every `dsp:sp`
    /// paragraph it generates, and the `spcAft` is almost never zero:
    /// across this corpus's drawing parts it is `35%` 228 times and
    /// `15%` 35 times, against `spcBef` `0%` on all 290. Dropping them
    /// packed every multi-paragraph body panel tight — `poi_customGeo.
    /// pptx` slide 47's longest column ran a measured 13px short of
    /// PowerPoint's own export by its last line, and its middle column
    /// 16px.
    ///
    /// Both are summed between one paragraph and the next, and a
    /// shape's first paragraph takes no `spcBef` — the identical
    /// convention (and the identical [`crate::text::spacing_to_emu`]
    /// 1.2em percentage base) [`crate::render::build_glyph_runs`]
    /// already applies to ordinary shape text, not a second model.
    pub space_before: Option<PctOrPts>,
    /// See [`Self::space_before`].
    pub space_after: Option<PctOrPts>,
    /// The bullet mark this paragraph carries, and the hanging indent
    /// that makes room for it. `None` for an unbulleted paragraph.
    ///
    /// Two producers, and they do not overlap. On the **drawing-part**
    /// path this is `a:pPr/a:buChar@char` plus `a:pPr@marL`, read
    /// directly ([`read_txbody_paragraphs`]) because PowerPoint writes
    /// both onto every bulleted `dsp:sp` paragraph it generates. On the
    /// **layout-definition** path there is no `dsp:txBody` to read, so
    /// [`crate::diagram_layout`] derives the pair from the layout's own
    /// `dgm:param type="stBulletLvl"` instead and overwrites whatever
    /// came back from the shared paragraph reader.
    pub bullet: Option<DiagramBullet>,
}

/// A bulleted paragraph's mark plus its hanging indent, both in the
/// form the glyph-run builder needs.
///
/// PowerPoint writes the pair on every bulleted `dsp:sp` paragraph it
/// generates, and always as `marL = -indent`: the bullet mark sits at
/// `lIns + marL + indent`, i.e. flush at `lIns`, and the text is tabbed
/// to `lIns + marL`. That invariant held in all fifteen PowerPoint
/// round-trips this was measured against, which is why one field
/// carries both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagramBullet {
    /// The mark itself, shaped in the run's own font.
    pub ch: char,
    /// `a:pPr@marL` — how far right of the mark the text starts.
    pub mar_l_emu: i64,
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
    /// `a:rPr/a:solidFill`'s own resolved color -- the run's **direct**
    /// character color, which outranks the shape-wide `dsp:style/
    /// a:fontRef` tier ([`ResolvedDiagramShape::text_color`]) whenever it
    /// resolves.
    ///
    /// `poi_smartart-simple.pptx`'s middle ellipse authors `<a:rPr ...
    /// b="1" i="1"><a:solidFill><a:schemeClr val="bg1"/></a:solidFill>
    /// </a:rPr>` on its `def` run, and PowerPoint's own export paints
    /// that label white on the dark gradient. This engine painted it in
    /// the fontRef's `tx1` black, because a `dsp:txBody` run's own
    /// `a:rPr` was read for `@sz` and nothing else.
    ///
    /// `None` when the run authors no direct `a:solidFill`, or authors
    /// one whose color does not resolve -- absent, never fabricated, so
    /// the shape-wide tier still applies.
    pub color: Option<ResolvedColor>,
    /// `a:rPr@b`, over ECMA's `ST_Boolean` lexical space; `false` when
    /// absent.
    pub bold: bool,
    /// `a:rPr@i`, same reading; `false` when absent.
    pub italic: bool,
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
    diagram_rel_id_in_graphic_frame_bag(bag, "r:dm")
}

/// [`diagram_data_rel_id_in_graphic_frame_bag`] generalised to any one of
/// `dgm:relIds`' four sibling attributes: `r:dm` (data), `r:lo` (layout),
/// `r:qs` (quick style) and `r:cs` (colors).
///
/// The data part is the only one the drawing-part chain needs, which is
/// why the public wrapper above names it specifically. The other three
/// are needed only by [`crate::diagram_layout`], for a diagram whose
/// drawing part carries no geometry and has to be laid out from the
/// layout definition instead.
#[must_use]
pub(crate) fn diagram_rel_id_in_graphic_frame_bag(bag: &UnknownBag, attr: &str) -> Option<String> {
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
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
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
#[allow(clippy::too_many_arguments)]
pub fn resolve_slide_diagrams(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    xml_limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    theme_raw: Option<&RawTree>,
) -> Vec<(ObjectId, Vec<ResolvedDiagramShape>)> {
    let font_scheme = theme_raw.map(crate::theme::read_font_scheme);
    slide_diagram_frames(tree)
        .into_iter()
        .filter_map(|(frame_id, dm_rid)| {
            let shapes =
                load_dsp_shapes(package, slide_part_name, &dm_rid, xml_limits, clr_map, scheme)
                    .unwrap_or_default();
            // A drawing part that is absent, unparseable, or present but
            // EMPTY all land here. The third case is a real corpus shape:
            // `lo_sd_table-list.pptx` ships a 436-byte `dsp:spTree` with
            // zero `dsp:sp`, and treating "present" as "has geometry" is
            // what left that frame unpainted. Fall through to laying the
            // diagram out from its own layout definition, which refuses
            // (resolves empty) for every layout it is not verified
            // against -- see `crate::diagram_layout`.
            if shapes.is_empty() {
                let synthesized = synthesize_from_layout_definition(
                    tree,
                    package,
                    slide_part_name,
                    &dm_rid,
                    xml_limits,
                    frame_id,
                    clr_map,
                    scheme,
                    theme_raw,
                );
                return match synthesized {
                    Some(s) if !s.is_empty() => Some((frame_id, s)),
                    _ => None,
                };
            }
            let mut resolved: Vec<ResolvedDiagramShape> = shapes
                .into_iter()
                .map(|s| ResolvedDiagramShape {
                    off_emu: s.off_emu,
                    ext_emu: s.ext_emu,
                    rot_60kdeg: s.rot_60kdeg,
                    flip_h: s.flip_h,
                    flip_v: s.flip_v,
                    // The shape's own `a:prstGeom` span, so an
                    // authored `a:avLst` guide reaches the preset table
                    // (see `RawDspShape::prst_geom_span` for the fixture
                    // and the 27px-against-16px it was worth). Bytes that
                    // are not UTF-8 degrade to `""`, which is the ECMA
                    // default guide -- never a fabricated one.
                    kind: s.prst.as_deref().map_or(PathKind::Rect, |p| {
                        let av = s
                            .prst_geom_span
                            .as_deref()
                            .and_then(|b| std::str::from_utf8(b).ok())
                            .unwrap_or("");
                        preset_name_kind(p, av)
                    }),
                    custom_path: None,
                    // The whole `a:solidFill` span, through the shared
                    // base-plus-transform-chain reader every other color
                    // site in this engine already uses -- so an authored
                    // `a:alpha` reaches `ResolvedColor::a` instead of
                    // being replaced by an invented opaque 255, and an
                    // `a:srgbClr` fill resolves at all. See
                    // `RawDspShape::fill_span`.
                    fill: s
                        .fill_span
                        .as_deref()
                        .and_then(|b| resolve_diagram_color_span(b, clr_map, scheme)),
                    // Already resolved to bytes back in `load_dsp_shapes`
                    // (needs the drawing part's own name + `package`, not
                    // `clr_map`/`scheme` — a plain field carry, not a
                    // color-resolution step like `fill`/`line`/
                    // `text_color` above/below).
                    fill_image_bytes: s.fill_image_bytes,
                    fill_image_grayscale: s.fill_image_grayscale,
                    // Same "raw here, resolved once `clr_map`/`scheme`
                    // are in scope" split as `fill`/`line`/`text_color`
                    // above/below -- the stop colors are `a:schemeClr`
                    // references carrying `a:tint`/`a:shade`/`a:satMod`
                    // transform chains, which only `crate::theme`'s own
                    // resolver can turn into RGB.
                    gradient: s
                        .grad_fill
                        .as_ref()
                        .and_then(|g| resolve_gradient_fill(g, clr_map, scheme)),
                    line: s
                        .line_span
                        .as_deref()
                        .and_then(|b| resolve_diagram_color_span(b, clr_map, scheme)),
                    // `a:effectLst/a:outerShdw` -- the same "raw span
                    // captured at read time, resolved once `clr_map`/
                    // `scheme` are in scope" split as `fill`/`line`/
                    // `gradient` above, through the reader an ordinary
                    // `p:sp`'s own direct effect list already uses
                    // (`outer_shadow_in_diagram_sp_pr`).
                    shadow: s
                        .effect_lst
                        .as_deref()
                        .and_then(|e| outer_shadow_in_diagram_sp_pr(e, clr_map, scheme)),
                    shape3d: s
                        .scene3d
                        .as_deref()
                        .and_then(|scene| std::str::from_utf8(scene).ok())
                        .and_then(|scene| {
                            crate::theme::shape3d_from_markup(
                                scene,
                                s.sp3d.as_deref().and_then(|b| std::str::from_utf8(b).ok()),
                            )
                        }),
                    text_color: s
                        .font_span
                        .as_deref()
                        .and_then(|b| resolve_diagram_color_span(b, clr_map, scheme)),
                    // Geometry and alignment, not color -- read whole in
                    // `read_dsp_sp` and carried through, same plain field
                    // carry as `fill_image_bytes` above.
                    text_box_emu: s.text_box_emu,
                    text_box_rot_60kdeg: s.text_box_rot_60kdeg,
                    text_insets: s.text_insets,
                    text_vert: s.text_vert,
                    paragraphs: s.paragraphs,
                    text_typeface: s
                        .font_span
                        .as_deref()
                        .and_then(|b| font_ref_typeface(b, font_scheme.as_ref())),
                    line_width_emu: s.line_width_emu,
                })
                .collect();
            // PowerPoint sets a `homePlate`'s text in the preset's own text rectangle, which the layout engine's `dsp:txXfrm` does not carry.
            for shape in &mut resolved {
                shape.text_box_emu = home_plate_text_box(
                    shape.kind,
                    shape.off_emu,
                    shape.ext_emu,
                    shape.rot_60kdeg,
                    shape.flip_h,
                    shape.text_box_emu,
                );
            }
            Some((frame_id, resolved))
        })
        .collect()
}

/// A half turn in `a:xfrm@rot`'s 60000ths of a degree.
const HALF_TURN_60KDEG: i64 = 10_800_000;

/// The text box of a `homePlate` drawing shape: the layout engine's own `dsp:txXfrm` rectangle (the shape's box when it writes none) less the preset's
/// own text-rectangle inset, which PowerPoint applies on top of it -- `GeomLec1` slide 9's four boxes carry a `dsp:txXfrm` that IS the shape's box,
/// and PowerPoint sets their lines in the box less half the point's depth on the pointed side
/// ([`crate::shape_kind::PresetTextRect::HomePlate`]: 12.0 px off the centre in the first box, the third box's first line one word shorter).
///
/// The inset is in the SHAPE's frame and the text box is in the page's, so it is carried across by the shape's own turn: a half turn puts the point on
/// the page's left, a flip on its own does the same, both undo each other. Any other turn is left as the layout engine wrote it rather than guessed
/// at, as is every other preset and a text box the layout engine already pulled in further than the preset does.
fn home_plate_text_box(
    kind: PathKind,
    off: (i64, i64),
    ext: (i64, i64),
    rot_60kdeg: i64,
    flip_h: bool,
    text_box: Option<((i64, i64), (i64, i64))>,
) -> Option<((i64, i64), (i64, i64))> {
    let PathKind::HomePlate { adj } = kind else {
        return text_box;
    };
    let turn = rot_60kdeg.rem_euclid(2 * HALF_TURN_60KDEG);
    if turn != 0 && turn != HALF_TURN_60KDEG {
        return text_box;
    }
    let (_, _, inset, _) =
        preset_text_rect_insets_emu(PresetTextRect::HomePlate { adj }, ext.0, ext.1);
    let (box_off, box_ext) = text_box.unwrap_or((off, ext));
    let (mut left, mut right) = (box_off.0, box_off.0 + box_ext.0);
    if flip_h ^ (turn == HALF_TURN_60KDEG) {
        left = left.max(off.0 + inset);
    } else {
        right = right.min(off.0 + ext.0 - inset);
    }
    if right <= left {
        return text_box;
    }
    Some(((left, box_off.1), (right - left, box_ext.1)))
}

/// The typeface a `dsp:style/a:fontRef` span names: its `@idx` (`minor` / `major`) looked up in the deck's font scheme.
fn font_ref_typeface(
    span: &[u8],
    font_scheme: Option<&crate::theme::FontScheme>,
) -> Option<String> {
    let text = std::str::from_utf8(span).ok()?;
    let at = text.find("idx=\"")? + 5;
    let idx = text.get(at..)?.split('"').next()?;
    let scheme = font_scheme?;
    match idx {
        "minor" => scheme.minor_latin.clone(),
        "major" => scheme.major_latin.clone(),
        _ => None,
    }
}

/// The no-drawing-part fallback: resolve this frame's own layout, colors
/// and quick-style parts (its `dgm:relIds@r:lo`/`@r:qs`/`@r:cs`, each
/// navigated exactly the way [`load_dsp_shapes`] navigates `@r:dm`) plus
/// the frame's own `a:ext`, and hand all four to
/// [`crate::diagram_layout::synthesize_diagram_shapes`].
///
/// `None` when any of the four parts is missing or unparseable, or when
/// the frame authors no `a:ext` -- there is no box to lay anything out
/// in, and a fabricated one would place shapes at an invented size.
#[allow(clippy::too_many_arguments)]
fn synthesize_from_layout_definition(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    dm_rid: &str,
    xml_limits: &XmlLimits,
    frame_id: ObjectId,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    theme_raw: Option<&RawTree>,
) -> Option<Vec<ResolvedDiagramShape>> {
    let bag = diagram_frame_bag(&tree.shapes, frame_id)?;
    let ext = diagram_frame_ext_emu(&tree.shapes, frame_id)?;
    let data_name = package
        .rel_graph()
        .edge(slide_part_name, dm_rid)?
        .navigable_target()?;
    let data_tree = package.part(data_name)?.xml(xml_limits).ok()?;
    let mut part_by_attr = |attr: &str| -> Option<&RawTree> {
        let rid = diagram_rel_id_in_graphic_frame_bag(bag, attr)?;
        let name = package
            .rel_graph()
            .edge(slide_part_name, &rid)?
            .navigable_target()?;
        package.part(name)?.xml(xml_limits).ok()
    };
    let layout_tree = part_by_attr("r:lo")?;
    let colors_tree = part_by_attr("r:cs")?;
    let quick_style_tree = part_by_attr("r:qs")?;
    Some(crate::diagram_layout::synthesize_diagram_shapes(
        data_tree,
        layout_tree,
        colors_tree,
        quick_style_tree,
        ext,
        clr_map,
        scheme,
        theme_raw,
    ))
}

/// The `p:graphicFrame`'s own `UnknownBag`, found by identity, recursing
/// into groups the same way [`crate::shape_kind::slide_diagram_frames`]
/// does when it collects these frames in the first place.
fn diagram_frame_bag(nodes: &[ShapeNode], frame_id: ObjectId) -> Option<&UnknownBag> {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) if gf.id == frame_id => return Some(&gf.unknown),
            ShapeNode::Group(g) => {
                if let Some(b) = diagram_frame_bag(&g.children, frame_id) {
                    return Some(b);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `p:graphicFrame`'s own `p:xfrm/a:ext` in EMU -- the box the
/// diagram's root layout node fills, and the denominator of every
/// `refType="w"`/`"h"` fraction in the layout definition. `None` for a
/// frame with no `a:ext`, which refuses the whole fallback rather than
/// laying out into an invented extent.
fn diagram_frame_ext_emu(nodes: &[ShapeNode], frame_id: ObjectId) -> Option<(i64, i64)> {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) if gf.id == frame_id => {
                let ext = gf.xfrm.as_ref()?.ext.as_ref()?;
                return Some((ext.cx, ext.cy));
            }
            ShapeNode::Group(g) => {
                if let Some(e) = diagram_frame_ext_emu(&g.children, frame_id) {
                    return Some(e);
                }
            }
            _ => {}
        }
    }
    None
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
    rot_60kdeg: i64,
    flip_h: bool,
    flip_v: bool,
    prst: Option<String>,
    /// `dsp:spPr/a:prstGeom`'s own raw byte span -- the whole element,
    /// so the `a:avLst` guides inside it survive to
    /// [`crate::shape_kind::preset_name_kind`], which scans exactly this
    /// span for an authored `adj`.
    ///
    /// **An authored guide is not a refinement here, it is the shape.**
    /// `Test_Examples/pptx/poi_customGeo.pptx` slide13's SmartArt panels
    /// author `<a:gd name="adj" fmla="val 10000"/>` on every `roundRect`
    /// in `diagrams/drawing7.xml`. Passing `""` instead -- which this
    /// reader did, as a disclosed narrowing -- resolved each one to
    /// ECMA's documented default `16667` and painted a corner radius
    /// `1.67x` too large: measured against that deck's own PowerPoint
    /// export, the first panel's top-left arc spans 27px where
    /// PowerPoint's spans 16.
    prst_geom_span: Option<Vec<u8>>,
    /// `dsp:spPr/a:solidFill`'s own raw byte span -- the whole element,
    /// not just the color's name, so its `EG_ColorChoice` child's own
    /// transform chain survives to [`resolve_slide_diagrams`].
    ///
    /// **The chain is not decoration.** `poi_smartart-simple.pptx`'s two
    /// `accent4` ellipses author `<a:schemeClr val="accent4"><a:alpha
    /// val="50000"/>...</a:schemeClr>`, and PowerPoint's own export paints
    /// them at half opacity over the shapes behind: pale yellow where the
    /// slide is white, mint green where the teal gradient ellipse shows
    /// through. Reading only `@val` painted both a flat, opaque
    /// `FFC000` that also hid the ellipses underneath. `a:srgbClr` (and
    /// `a:sysClr`/`a:prstClr`) resolve here too, for the same reason: the
    /// old reader returned `None` for them, i.e. no fill at all.
    fill_span: Option<Vec<u8>>,
    fill_image_bytes: Option<Vec<u8>>,
    fill_image_grayscale: bool,
    grad_fill: Option<GradientFill>,
    /// `dsp:spPr/a:ln/a:solidFill`'s own raw byte span -- [`Self::
    /// fill_span`]'s stroke-side twin, read and resolved identically.
    line_span: Option<Vec<u8>>,
    /// `dsp:spPr/a:ln@w` in EMU -- the stroke's own authored width,
    /// `None` when the element omits it (then the raster's own default
    /// hairline applies, exactly as before).
    line_width_emu: Option<i64>,
    /// `dsp:spPr/a:effectLst`'s own raw byte span, kept unresolved until
    /// `clr_map`/`scheme` are in scope — the same "raw here, resolved in
    /// [`resolve_slide_diagrams`]" split `fill_span`/`line_span`/
    /// `grad_fill` already take, since an `a:outerShdw`'s color is an
    /// `EG_ColorChoice` that only `crate::theme` can turn into RGB.
    effect_lst: Option<Vec<u8>>,
    /// `dsp:spPr/a:scene3d` and `a:sp3d`, as written: what lights the shape ([`crate::theme::shape3d_from_markup`]).
    scene3d: Option<Vec<u8>>,
    sp3d: Option<Vec<u8>>,
    /// `dsp:style/a:fontRef`'s own raw byte span -- the text color's
    /// style-matrix tier, read whole for the same reason [`Self::
    /// fill_span`] is.
    font_span: Option<Vec<u8>>,
    text_box_emu: Option<((i64, i64), (i64, i64))>,
    text_box_rot_60kdeg: Option<i64>,
    text_insets: TextInsets,
    text_vert: CellTextDirection,
    paragraphs: Vec<DiagramParagraph>,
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
    clr_map: &ClrMap,
    scheme: &ColorScheme,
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
        clr_map,
        scheme,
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
    clr_map: &ClrMap,
    scheme: &ColorScheme,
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
        if let Some(shape) = read_dsp_sp(tree, child, package, drawing_part_name, clr_map, scheme) {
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
    clr_map: &ClrMap,
    scheme: &ColorScheme,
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
    // `a:xfrm`'s own rotation/flip attributes. A `dsp:sp` uses the exact
    // same `a:xfrm` grammar an ordinary `p:sp` does (it is the same
    // DrawingML element), so `rot` is 60000ths of a degree clockwise
    // about the box center and normalizes through the shared
    // `normalize_rot_60k`. Absent/unparseable -> no rotation, no flip:
    // the pre-existing behavior, never a fabricated angle.
    let rot_60kdeg = element_attr_i64(tree, xfrm, b"rot")
        .and_then(|r| i32::try_from(r).ok())
        .map_or(0, normalize_rot_60k);
    let flip_h = dsp_xfrm_flip(tree, xfrm, b"flipH");
    let flip_v = dsp_xfrm_flip(tree, xfrm, b"flipV");

    let prst_geom = direct_child_by_local(tree, sp_pr, b"prstGeom");
    let prst = prst_geom.and_then(|n| element_attr_utf8(tree, n, b"prst"));
    // The whole element, for the same reason `fill_span` below is a span
    // and not a name: the `a:avLst` guides live inside it and are what
    // `preset_name_kind` scans.
    let prst_geom_span = prst_geom
        .map(|n| tree.node(n).span)
        .map(|span| tree.bytes(span).to_vec());

    // Fill: spPr's own DIRECT solidFill child only -- a recursive search
    // would reach into `a:ln`'s own nested solidFill (the stroke color)
    // whenever the fill choice is absent.
    // Read as a whole raw span rather than as a scheme NAME: an
    // `EG_ColorChoice` carries its own `a:alpha`/`a:tint`/... transform
    // chain, and `a:srgbClr`/`a:sysClr`/`a:prstClr` are equally legal
    // choices here -- see `RawDspShape::fill_span` for what dropping
    // either cost on a real fixture.
    let fill_span = direct_child_by_local(tree, sp_pr, b"solidFill")
        .map(|n| tree.node(n).span)
        .map(|span| tree.bytes(span).to_vec());
    // Picture fill: spPr's own DIRECT blipFill child (mutually exclusive
    // with `solidFill` above per ECMA's `EG_FillProperties` choice group —
    // a real `dsp:sp` authors at most one). `a:blip@r:embed` resolves
    // against `drawing_part_name`'s own rels (see this function's own doc
    // comment); an `r:link`-only blip, or an embed rid that does not
    // resolve to a real media part, leaves `fill_image_bytes` `None` —
    // same "absent, never fabricated" posture as `fill_span`.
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
    // Gradient fill: spPr's own DIRECT `a:gradFill` child -- the third
    // arm of the same `EG_FillProperties` choice group as `solidFill`/
    // `blipFill` above, and the one PowerPoint's own SmartArt quick
    // styles reach for constantly (every `a:fillRef idx="3"`-styled node
    // in a real `dsp:drawing` fallback authors a two-stop
    // `tint`/`shade`/`satMod` gradient rather than a flat color). The
    // element's own raw byte span is handed to `crate::theme`'s shared
    // `a:gsLst`/`a:lin` grammar rather than re-walking it here -- see
    // `grad_fill_from_span`'s own doc comment. Non-UTF-8 bytes (which a
    // conformant OOXML part never contains) or a shade path outside the
    // disclosed linear-only scope degrade to `None`, i.e. exactly the
    // pre-existing no-fill behavior, never a fabricated color.
    let grad_fill = direct_child_by_local(tree, sp_pr, b"gradFill")
        .map(|n| tree.node(n).span)
        .and_then(|span| std::str::from_utf8(tree.bytes(span)).ok())
        .and_then(grad_fill_from_span);
    let line_span = direct_child_by_local(tree, sp_pr, b"ln")
        .and_then(|ln| direct_child_by_local(tree, ln, b"solidFill"))
        .map(|n| tree.node(n).span)
        .map(|span| tree.bytes(span).to_vec());
    // `a:ln@w`, off the SAME `a:ln` the color above comes from. A
    // non-positive width is dropped rather than passed on: ECMA's
    // `ST_LineWidth` is a non-negative measure, `0` means the authoring
    // tool wrote "no width" rather than "a zero-wide line", and the
    // raster's own hairline is the honest answer for both (REL-REQ-5 --
    // never fabricate, never hand a backend a degenerate value).
    let line_width_emu = direct_child_by_local(tree, sp_pr, b"ln")
        .and_then(|ln| element_attr_i64(tree, ln, b"w"))
        .filter(|w| *w > 0);
    // `a:effectLst` -- spPr's own DIRECT child, read the same raw-span way
    // `a:gradFill` above is, and for the same reason: the whole element,
    // resolved by `crate::theme`'s shared reader rather than re-walked
    // here. Kept as bytes (not resolved yet) because the shadow's own
    // color needs `clr_map`/`scheme`, which this function does not hold --
    // `RawDspShape::effect_lst`'s own doc comment.
    let effect_lst = direct_child_by_local(tree, sp_pr, b"effectLst")
        .map(|n| tree.node(n).span)
        .map(|span| tree.bytes(span).to_vec());
    // `a:scene3d` / `a:sp3d`: a drawing part always writes its shapes' 3-D out in full, so there is no theme tier to consult.
    let scene3d = direct_child_by_local(tree, sp_pr, b"scene3d")
        .map(|n| tree.bytes(tree.node(n).span).to_vec());
    let sp3d =
        direct_child_by_local(tree, sp_pr, b"sp3d").map(|n| tree.bytes(tree.node(n).span).to_vec());
    // `dsp:sp`'s own `dsp:style/a:fontRef/a:schemeClr@val` -- a run with
    // no direct color (the common case: PowerPoint's diagram-drawing
    // fallback authors `a:rPr` bare, `<a:t>A</a:t>`, no `a:solidFill`
    // anywhere) inherits its character color from here, the same style-
    // matrix mechanism a plain `p:sp`'s `p:style/a:fontRef` already is
    // for `xenon-core::theme::shape_style_font_ref` -- `dsp:style` is a
    // different namespace but the identical local-name shape
    // (`a:fontRef` wraps the color ref directly, no `a:solidFill`
    // wrapper, unlike `spPr`'s fill/line above).
    let font_span = direct_child_by_local(tree, sp, b"style")
        .and_then(|style| direct_child_by_local(tree, style, b"fontRef"))
        .map(|n| tree.node(n).span)
        .map(|span| tree.bytes(span).to_vec());

    let tx_body = direct_child_by_local(tree, sp, b"txBody");
    let paragraphs = tx_body
        .map(|tx| read_txbody_paragraphs(tree, tx, AlignKind::Left, 100_000, clr_map, scheme))
        .unwrap_or_default();
    // `dsp:txXfrm` -- the layout engine's own pre-computed TEXT rectangle,
    // a direct child of `dsp:sp` and a sibling (never a descendant) of
    // `dsp:spPr`, so `direct_child_by_local` cannot confuse it with the
    // shape's own `a:xfrm` above (`dsp_sp_text_box_is_the_txxfrm_not_the_
    // shape_xfrm` pins that both ways). Read only when BOTH `a:off` and
    // `a:ext` parse -- a half-read rectangle would place text against a
    // fabricated box, so it degrades to `None` (= the shape's own box)
    // instead. See `ResolvedDiagramShape::text_box_emu`.
    let text_box_emu = direct_child_by_local(tree, sp, b"txXfrm").and_then(|tx| {
        let off = direct_child_by_local(tree, tx, b"off")?;
        let ext = direct_child_by_local(tree, tx, b"ext")?;
        Some((
            (
                element_attr_i64(tree, off, b"x")?,
                element_attr_i64(tree, off, b"y")?,
            ),
            (
                element_attr_i64(tree, ext, b"cx")?,
                element_attr_i64(tree, ext, b"cy")?,
            ),
        ))
    });
    // `dsp:txXfrm@rot` -- read whether or not the off/ext pair above
    // parsed, since a turn with no readable rectangle has to degrade the
    // same way the rectangle itself does.
    let text_box_rot_60kdeg = direct_child_by_local(tree, sp, b"txXfrm")
        .and_then(|tx| element_attr_i64(tree, tx, b"rot"));
    let body_pr = tx_body.and_then(|tx| direct_child_by_local(tree, tx, b"bodyPr"));
    let text_insets =
        body_pr.map_or_else(TextInsets::default, |bp| read_body_pr_insets(tree, bp));
    // `a:bodyPr@vert` -- ECMA's `ST_TextVerticalType`. Only the two
    // quarter turns are modelled; `wordArtVert`/`eaVert`/`mongolianVert`
    // and an unrecognised value all stay `Horz`, i.e. exactly the
    // pre-existing behaviour, never a guessed turn.
    let text_vert = body_pr
        .and_then(|bp| element_attr_utf8(tree, bp, b"vert"))
        .map_or(CellTextDirection::Horz, |v| match v.as_str() {
            "vert" => CellTextDirection::Vert,
            "vert270" => CellTextDirection::Vert270,
            _ => CellTextDirection::Horz,
        });

    Some(RawDspShape {
        off_emu,
        ext_emu,
        rot_60kdeg,
        flip_h,
        flip_v,
        prst,
        prst_geom_span,
        fill_span,
        fill_image_bytes,
        fill_image_grayscale,
        grad_fill,
        line_span,
        line_width_emu,
        effect_lst,
        scene3d,
        sp3d,
        font_span,
        text_box_emu,
        text_box_rot_60kdeg,
        text_insets,
        text_vert,
        paragraphs,
    })
}

/// One diagram shape's `spPr`-level `a:effectLst` byte span -> its
/// resolved `a:outerShdw`, or `None`.
///
/// A `dsp:spPr` (drawing part) and a `dgm:spPr` (a `data1.xml` point's own
/// stored formatting) are **the same DrawingML `CT_ShapeProperties`
/// element** under two namespaces, and both hold an ordinary
/// `a:effectLst` — so both route through the very same
/// [`crate::theme::resolve_shape_effect_shadow_full`] an ordinary `p:sp`'s
/// own direct `p:spPr/a:effectLst` already goes through, rather than a
/// second copy of that reader. The span is handed over as the single
/// entry of a freshly built [`UnknownBag`] because that is the shape that
/// function reads a `p:spPr`'s preserved-unknown children in; the anchor
/// is irrelevant to reading (it only ever matters when a bag is
/// re-serialized) and [`Anchor::AtEnd`] is the neutral choice.
///
/// The empty `shape_bag` is deliberate and is exactly what makes the
/// `a:effectRef` tier not fire: see [`ResolvedDiagramShape::shadow`]'s own
/// "disclosed gap" note. `theme_tree: None` says the same thing a second
/// way — with no style ref there is nothing to look up in the theme's
/// `a:effectStyleLst`, and that function already degrades gracefully on
/// `None` rather than fabricating a shadow.
/// One diagram color element's raw byte span -> a resolved color.
///
/// A thin `&[u8]`-taking wrapper over [`crate::diagram_layout::
/// resolve_color_span`], which is the same base-plus-transform-chain
/// resolution (`crate::theme::color_ref_in` + `apply_color_transforms`)
/// the layout-synthesis path has always used for `colors1.xml` entries --
/// shared rather than copied, so a dsp fill and a synthesized fill can
/// never disagree about what `<a:schemeClr val="accent4"><a:alpha
/// val="50000"/></a:schemeClr>` means. `None` for a non-UTF-8 span (which
/// a conformant OOXML part never contains), a span with no recognized
/// color child, or an unresolvable one -- absent, never fabricated.
fn resolve_diagram_color_span(
    span: &[u8],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    crate::diagram_layout::resolve_color_span(std::str::from_utf8(span).ok()?, clr_map, scheme)
}

pub(crate) fn outer_shadow_in_diagram_sp_pr(
    effect_lst: &[u8],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let mut sp_pr_bag = UnknownBag::new();
    sp_pr_bag.push(Anchor::AtEnd, effect_lst.to_vec());
    resolve_shape_effect_shadow_full(&UnknownBag::new(), &sp_pr_bag, None, clr_map, scheme)
}

/// One `a:bodyPr`'s own `@lIns`/`@tIns`/`@rIns`/`@bIns`/`@anchor` ->
/// [`TextInsets`]. Each attribute falls back **independently** to the
/// ECMA default an ordinary `p:sp` uses ([`DEFAULT_INSET_L_EMU`] and
/// siblings, [`crate::text::AnchorKind`]'s own `Top`), so a `dsp:txBody`
/// that authors only some of them resolves the rest exactly the way the
/// slide-shape path already does rather than collapsing them all to zero.
/// A present-but-unparseable value falls back the same way -- never a
/// half-read inset.
///
/// `line_spacing_pct1000` stays 100%: `a:pPr/a:lnSpc` is out of this
/// slice's scope (see [`ResolvedDiagramShape::text_insets`]).
fn read_body_pr_insets(tree: &RawTree, body_pr: usize) -> TextInsets {
    let inset = |attr: &[u8], default: i64| element_attr_i64(tree, body_pr, attr).unwrap_or(default);
    TextInsets {
        l: inset(b"lIns", DEFAULT_INSET_L_EMU),
        t: inset(b"tIns", DEFAULT_INSET_T_EMU),
        r: inset(b"rIns", DEFAULT_INSET_R_EMU),
        b: inset(b"bIns", DEFAULT_INSET_B_EMU),
        anchor: element_attr_utf8(tree, body_pr, b"anchor")
            .as_deref()
            .and_then(anchor_kind)
            .unwrap_or(AnchorKind::Top),
        ..TextInsets::default()
    }
}

/// One `a:pPr`'s own `a:spcBef`/`a:spcAft` wrapper -> its
/// `a:spcPct`/`a:spcPts` value.
///
/// Direct children both hops, never a descendant search: `a:pPr` can
/// also carry `a:lnSpc`, whose own `a:spcPct` is a line *height* and not
/// an inter-paragraph gap at all, and the two must never be confused.
/// `a:spcPct` is checked first because `CT_TextSpacing` is a choice
/// group -- at most one is ever present -- and a percentage is by far
/// the common authoring; the identical ordering (and the identical
/// `None`-when-unparseable posture) [`crate::text`]'s own two readers
/// for this same grammar already use.
fn ppr_spacing(tree: &RawTree, p_pr: usize, tag: &[u8]) -> Option<PctOrPts> {
    let wrapper = direct_child_by_local(tree, p_pr, tag)?;
    if let Some(pct) = direct_child_by_local(tree, wrapper, b"spcPct") {
        return element_attr_i64(tree, pct, b"val")
            .and_then(|v| i32::try_from(v).ok())
            .map(PctOrPts::Pct);
    }
    let pts = direct_child_by_local(tree, wrapper, b"spcPts")?;
    element_attr_i64(tree, pts, b"val")
        .and_then(|v| i32::try_from(v).ok())
        .map(PctOrPts::Pts)
}

/// `@anchor`'s ECMA `ST_TextAnchoringType` lexical space (5 values) --
/// this module's own copy of the identical mapping `xenon_model::lift`
/// applies to an ordinary `p:sp`'s `a:bodyPr@anchor`, kept local for the
/// same reason every other RawTree helper in this module is (that one is
/// private to its own crate's typed lift path, which never sees a
/// `dsp:` part).
fn anchor_kind(s: &str) -> Option<AnchorKind> {
    Some(match s {
        "t" => AnchorKind::Top,
        "ctr" => AnchorKind::Center,
        "b" => AnchorKind::Bottom,
        "just" => AnchorKind::Justify,
        "dist" => AnchorKind::Distribute,
        _ => return None,
    })
}

/// `@algn`'s ECMA `ST_TextAlignType` lexical space (7 values) -- the
/// horizontal sibling of [`anchor_kind`] above, and this module's own
/// copy for the same reason.
fn align_kind(s: &str) -> Option<AlignKind> {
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

/// One `a:xfrm@flipH`/`@flipV` boolean, over the `ST_Boolean` lexical
/// space ECMA-376 actually allows (`"1"`/`"true"`, and their `"0"`/
/// `"false"` negatives) -- the same two-spelling pair
/// `xenon_model::lift`'s own `parse_bool` accepts for an ordinary
/// `p:sp`'s identical attributes. Absent or unrecognized -> `false`, the
/// pre-existing no-flip behavior.
fn dsp_xfrm_flip(tree: &RawTree, xfrm: usize, attr: &[u8]) -> bool {
    dsp_bool_attr(tree, xfrm, attr)
}

/// One `ST_Boolean` attribute of `node`, over the lexical space ECMA-376
/// actually allows (`"1"`/`"true"`, and their `"0"`/`"false"` negatives).
/// Absent or unrecognized -> `false` -- shared by `a:xfrm@flipH`/`@flipV`
/// and by a `dsp:txBody` run's own `a:rPr@b`/`@i`.
fn dsp_bool_attr(tree: &RawTree, node: usize, attr: &[u8]) -> bool {
    matches!(
        element_attr_utf8(tree, node, attr).as_deref(),
        Some("1" | "true")
    )
}

/// `dsp:txBody`'s direct `a:p` children, each its own direct `a:r` runs
/// (text via [`xenon_xml::text::element_text`]'s entity-decoding read,
/// size via a directly-authored `a:rPr@sz`) — the same paragraph/run
/// shape [`crate::table`]'s cell reader produces, over a parsed tree
/// instead of a raw span. A run with no `a:t` contributes an empty-text
/// entry (structurally present, nothing to shape), mirroring that
/// module's own posture.
pub(crate) fn read_txbody_paragraphs(
    tree: &RawTree,
    tx_body: usize,
    default_align: AlignKind,
    default_line_spacing_pct1000: i64,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<DiagramParagraph> {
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
            // The run's own DIRECT `a:solidFill` -- resolved here, through
            // the same span reader the shape's own fill goes through, so a
            // run color and a shape color can never disagree about a
            // transform chain. See `DiagramRun::color`.
            let color = r_pr
                .and_then(|rpr| direct_child_by_local(tree, rpr, b"solidFill"))
                .map(|n| tree.node(n).span)
                .and_then(|span| {
                    resolve_diagram_color_span(tree.bytes(span), clr_map, scheme)
                });
            let bold = r_pr.is_some_and(|rpr| dsp_bool_attr(tree, rpr, b"b"));
            let italic = r_pr.is_some_and(|rpr| dsp_bool_attr(tree, rpr, b"i"));
            let text = direct_child_by_local(tree, r, b"t")
                .and_then(|t| xenon_xml::text::element_text(tree, t).ok())
                .unwrap_or_default();
            runs.push(DiagramRun {
                text,
                sz_centipt,
                color,
                bold,
                italic,
            });
        }
        let p_pr = direct_child_by_local(tree, p, b"pPr");
        let align = p_pr
            .and_then(|ppr| element_attr_utf8(tree, ppr, b"algn"))
            .as_deref()
            .and_then(align_kind)
            .unwrap_or(default_align);
        // `a:lnSpc/a:spcPct@val` only -- an `a:spcPts` (absolute-point)
        // line height is a different quantity entirely and is left to the
        // caller's default rather than misread as a percentage.
        let line_spacing_pct1000 = p_pr
            .and_then(|ppr| direct_child_by_local(tree, ppr, b"lnSpc"))
            .and_then(|ln| direct_child_by_local(tree, ln, b"spcPct"))
            .and_then(|pct| element_attr_i64(tree, pct, b"val"))
            .unwrap_or(default_line_spacing_pct1000);
        // `a:lnSpc/a:spcPts@val`: the exact height, kept apart from the percentage (see `DiagramParagraph`).
        let line_spacing_exact_pts100 = p_pr
            .and_then(|ppr| direct_child_by_local(tree, ppr, b"lnSpc"))
            .and_then(|ln| direct_child_by_local(tree, ln, b"spcPts"))
            .and_then(|pts| element_attr_i64(tree, pts, b"val"))
            .filter(|&v| v > 0);
        // The paragraph's own bullet mark and hanging indent.
        //
        // `a:buChar` is one arm of ECMA's `EG_TextBulletChoice`, so it
        // cannot co-occur with `a:buNone`/`a:buAutoNum`/`a:buBlip`:
        // finding it is enough, and NOT finding it leaves the paragraph
        // unbulleted rather than inheriting a mark from anywhere. The
        // other three arms are out of scope here and resolve to no
        // bullet -- absent, never fabricated, same posture as every
        // other read in this module.
        //
        // `@char` is typed `xsd:string` but is a single character in
        // ECMA's own prose, and real parts lean on that: 23 of this
        // corpus's 35 bulleted `dsp:txBody` paragraphs author U+2022
        // TWICE, and PowerPoint's own export of them paints exactly one
        // mark. Hence `chars().next()`.
        //
        // `@marL` is the hanging indent the mark lives in. PowerPoint
        // writes `indent = -marL` on every one of those 35 paragraphs
        // (checked, all 35), which is the invariant
        // [`DiagramBullet::mar_l_emu`] already documents and the paint
        // side already assumes, so `@indent` itself is not read.
        let bullet = p_pr.and_then(|ppr| {
            let ch = direct_child_by_local(tree, ppr, b"buChar")
                .and_then(|bu| element_attr_utf8(tree, bu, b"char"))
                .and_then(|s| s.chars().next())?;
            Some(DiagramBullet {
                ch,
                mar_l_emu: element_attr_i64(tree, ppr, b"marL").unwrap_or(0).max(0),
            })
        });
        paragraphs.push(DiagramParagraph {
            align,
            line_spacing_pct1000,
            line_spacing_exact_pts100,
            runs,
            space_before: p_pr.and_then(|ppr| ppr_spacing(tree, ppr, b"spcBef")),
            space_after: p_pr.and_then(|ppr| ppr_spacing(tree, ppr, b"spcAft")),
            bullet,
        });
    }
    paragraphs
}

// ---------------------------------------------------------------------
// RawTree local-name helpers — this module's own copies, same tiny
// single-purpose shape as `crate::theme`'s own private ones (kept
// separate rather than shared, per that module's own "a future typed
// read path retires every raw-XML half together" note).
// ---------------------------------------------------------------------

pub(crate) fn find_first_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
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
pub(crate) fn direct_child_by_local(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == local)
    })
}

pub(crate) fn local_tag(name: &[u8]) -> &[u8] {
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
pub(crate) fn element_attr_utf8(tree: &RawTree, node: usize, attr: &[u8]) -> Option<String> {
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
pub(crate) fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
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

    /// A captured color span's own text, for the reader tests below.
    /// They exercise `read_dsp_sp`, which holds no clrMap/scheme and so
    /// resolves nothing -- what it is responsible for is capturing the
    /// RIGHT element, whole. Resolution is asserted separately, against
    /// PowerPoint's own export, by
    /// `real_world_poi_smartart_simple_paints_its_dsp_fill_alpha`.
    fn span_text(span: &Option<Vec<u8>>) -> Option<&str> {
        span.as_deref().map(|b| std::str::from_utf8(b).expect("utf-8"))
    }

    /// **An `a:ln` with no usable `@w` falls back to the raster's own
    /// hairline rather than to a fabricated width.** ECMA's
    /// `ST_LineWidth` is a non-negative measure, so a `w="0"` is the
    /// authoring tool writing "no width", not "a zero-wide line" -- and
    /// both it and an absent `@w` have to reach the backend as the same
    /// `None` the shape had before this was read at all.
    ///
    /// The stroke COLOUR is unaffected by any of this: a shape can state
    /// a colour and no width, and must still be stroked.
    #[test]
    fn a_dsp_shapes_stroke_width_is_only_read_when_it_is_usable() {
        const XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/><dsp:sp modelId="{A}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>a</a:t></a:r></a:p></dsp:txBody></dsp:sp><dsp:sp modelId="{B}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="200"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="0"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>b</a:t></a:r></a:p></dsp:txBody></dsp:sp><dsp:sp modelId="{C}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="400"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="38100"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>c</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 3);
        assert_eq!(shapes[0].line_width_emu, None, "an a:ln with no @w");
        assert_eq!(shapes[1].line_width_emu, None, "w=\"0\" is not a width");
        assert_eq!(shapes[2].line_width_emu, Some(38_100), "a real width");
        for (i, s) in shapes.iter().enumerate() {
            assert!(
                s.line_span.is_some(),
                "shape {i} states a stroke colour and must still be stroked"
            );
        }
    }

    /// A structural miniature of the fixture's own `drawing1.xml` (same
    /// element shapes, shortened values): two `dsp:sp` rects with
    /// scheme fill/line and one centered text run each, plus the
    /// `dsp:txXfrm` sibling that must NOT be misread as the shape xfrm.
    const MINI_DRAWING_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/><dsp:sp modelId="{X}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/></a:schemeClr></a:solidFill><a:ln w="12700"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:style><a:lnRef idx="2"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fillRef idx="1"><a:scrgbClr r="0" g="0" b="0"/></a:fillRef><a:effectRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="6500"/><a:t>A</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="999" y="999"/><a:ext cx="9" cy="9"/></dsp:txXfrm></dsp:sp><dsp:sp modelId="{Y}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="100" y="700"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="112233"/></a:solidFill></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>B</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

    /// A `roundRect` in a drawing part that authors its OWN corner
    /// guide must get that guide, not ECMA's default.
    ///
    /// `Test_Examples/pptx/poi_customGeo.pptx`'s `diagrams/drawing7.xml`
    /// writes `<a:gd name="adj" fmla="val 10000"/>` on all eighteen of
    /// its panels. Reading `""` instead resolved every one to `16667`
    /// and painted a corner `1.67x` too round -- 27px of arc against
    /// PowerPoint's own 16px on slide13's first panel, and **+4.147
    /// blur** over the eleven ground-truth points this reaches.
    /// REQ: SPEC-16 (preset geometry)
    #[test]
    fn a_diagram_shapes_preset_reads_its_own_authored_adj_guide() {
        const XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dsp="urn:dsp" xmlns:a="urn:a"><dsp:spTree><dsp:sp modelId="{A}"><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="300" cy="300"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 10000"/></a:avLst></a:prstGeom></dsp:spPr></dsp:sp><dsp:sp modelId="{B}"><dsp:spPr><a:xfrm><a:off x="0" y="400"/><a:ext cx="300" cy="300"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 2);
        let kind_of = |s: &RawDspShape| {
            let av = s
                .prst_geom_span
                .as_deref()
                .and_then(|b| std::str::from_utf8(b).ok())
                .unwrap_or("");
            crate::shape_kind::preset_name_kind(s.prst.as_deref().unwrap_or(""), av)
        };
        assert_eq!(
            kind_of(&shapes[0]),
            xenon_raster::scene::PathKind::RoundRect {
                radius_pct1000: 10_000
            },
            "the authored guide, not the default"
        );
        // **The empty `avLst` still means the default**, and that is not
        // the same claim: it is the state this reader used to produce for
        // BOTH shapes, so pinning it here is what shows the fix changed
        // only the authored case.
        assert_eq!(
            kind_of(&shapes[1]),
            xenon_raster::scene::PathKind::RoundRect {
                // `ROUND_RECT_DEFAULT_ADJ`, written out because that
                // constant is private to `crate::shape_kind`.
                radius_pct1000: 16_667
            },
            "an empty avLst is ECMA's documented default"
        );
    }

    #[test]
    fn dsp_shapes_in_drawing_reads_geometry_colors_and_text() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        // Neither `dsp:sp` here authors a `blipFill`, so this test needs
        // no real media part -- an empty-media package still exercises
        // the real `package`/`drawing_part_name` plumbing the function
        // signature now requires.
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 2);

        let a = &shapes[0];
        assert_eq!(a.off_emu, (100, 200), "spPr xfrm off, never dsp:txXfrm's");
        assert_eq!(a.ext_emu, (300, 400));
        assert_eq!(a.prst.as_deref(), Some("rect"));
        assert_eq!(
            span_text(&a.fill_span),
            Some(
                r#"<a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/></a:schemeClr></a:solidFill>"#
            ),
            "the fill's own a:solidFill, captured WHOLE -- the color's transform              children are part of the color and must survive to the resolver"
        );
        assert_eq!(
            span_text(&a.line_span),
            Some(r#"<a:solidFill><a:schemeClr val="lt1"/></a:solidFill>"#),
            "the a:ln-nested a:solidFill, kept distinct from the fill's"
        );
        assert_eq!(
            a.line_width_emu,
            Some(12_700),
            "a:ln@w, off the same a:ln the colour comes from"
        );
        assert_eq!(
            span_text(&a.font_span),
            Some(r#"<a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef>"#),
            "dsp:style/a:fontRef, distinct from spPr's fill/line"
        );
        assert_eq!(a.paragraphs.len(), 1);
        assert_eq!(a.paragraphs[0].runs.len(), 1);
        assert_eq!(a.paragraphs[0].runs[0].text, "A");
        assert_eq!(a.paragraphs[0].runs[0].sz_centipt, Some(6500));
        assert_eq!(
            a.paragraphs[0].align,
            AlignKind::Center,
            "a:pPr@algn=\"ctr\", read rather than defaulted"
        );
        assert_eq!(
            a.paragraphs[0].line_spacing_pct1000, 100_000,
            "this synthetic body authors no a:lnSpc -- the dsp path's own              ECMA default, not the 90% the layout fallback assumes"
        );
        assert_eq!(
            a.text_box_emu,
            Some(((999, 999), (9, 9))),
            "dsp:txXfrm IS read -- as the TEXT box, never as the shape's"
        );
        assert_eq!(
            a.text_insets.anchor,
            AnchorKind::Center,
            "a:bodyPr@anchor=\"ctr\""
        );
        assert_eq!(
            (a.text_insets.l, a.text_insets.t),
            (DEFAULT_INSET_L_EMU, DEFAULT_INSET_T_EMU),
            "this a:bodyPr authors no insets -- each falls back to ECMA's own"
        );

        let b = &shapes[1];
        assert_eq!(b.off_emu, (100, 700));
        assert_eq!(b.prst.as_deref(), Some("ellipse"));
        assert_eq!(
            span_text(&b.fill_span),
            Some(r#"<a:solidFill><a:srgbClr val="112233"/></a:solidFill>"#),
            "an a:srgbClr fill is captured too -- it is an ordinary              EG_ColorChoice, and the old scheme-name-only reader returned None              for it, i.e. painted no fill at all"
        );
        assert_eq!(b.line_span, None, "no a:ln authored at all");
        assert_eq!(b.line_width_emu, None, "and so no width either");
        assert_eq!(b.font_span, None, "no dsp:style authored at all");
        assert_eq!(
            b.fill_image_bytes, None,
            "neither shape here authors a:blipFill at all"
        );
        assert!(!b.fill_image_grayscale);
        assert_eq!(b.paragraphs[0].runs[0].text, "B");
        assert_eq!(b.paragraphs[0].runs[0].sz_centipt, None);
        assert_eq!(
            b.paragraphs[0].align,
            AlignKind::Left,
            "no a:pPr@algn at all -- ECMA's own default for a dsp paragraph"
        );
        assert_eq!(
            b.text_box_emu, None,
            "no dsp:txXfrm at all -- the shape's own box is the text box"
        );
        assert_eq!(
            b.text_insets.anchor,
            AnchorKind::Top,
            "a bare a:bodyPr authors no anchor -- ECMA's own default"
        );
    }

    #[test]
    fn dsp_shapes_skip_an_sp_with_no_xfrm() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr/></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        assert!(dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        ).is_empty());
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
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];
        assert_eq!(s.off_emu, (259428, 225551));
        assert_eq!(s.prst.as_deref(), Some("ellipse"));
        assert_eq!(
            s.fill_span, None,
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
            span_text(&s.line_span),
            Some(r#"<a:solidFill><a:schemeClr val="lt1"/></a:solidFill>"#),
            "the a:ln-nested a:solidFill is unaffected by the fill kind"
        );
    }

    #[test]
    fn dsp_shapes_blip_fill_grayscl_is_read_when_authored() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:blipFill><a:blip xmlns:r="urn:r" r:embed="rId1"><a:grayscl/></a:blip></a:blipFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let media_bytes = b"img".to_vec();
        let (package, drawing_part_name) = package_with_drawing_and_one_image(&media_bytes);
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].fill_image_bytes.as_deref(), Some(media_bytes.as_slice()));
        assert!(shapes[0].fill_image_grayscale);
    }

    #[test]
    fn dsp_shapes_blip_fill_with_a_dangling_rid_resolves_to_no_image_never_fabricated() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:blipFill><a:blip xmlns:r="urn:r" r:embed="rIdNoSuchRel"/></a:blipFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].fill_image_bytes, None);
        assert!(!shapes[0].fill_image_grayscale);
    }

    /// Byte-for-byte the driving fixture's own **first** `dsp:sp`
    /// (`Test_Examples/pptx/lo_sd_tdf125551.pptx` slide 1's own
    /// `ppt/diagrams/drawing2.xml`), confirming the exact gap this ticket
    /// closes: `spPr`'s direct fill child is `a:gradFill`, so neither
    /// `a:solidFill` nor `a:blipFill` is present and the shape resolved
    /// **no fill at all** before this change.
    const GRAD_FILL_DRAWING_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp modelId="{16523CB8-CA76-5F4B-AF63-C7EE6077DE76}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm rot="5400000"><a:off x="-181300" y="182575"/><a:ext cx="1208666" cy="846066"/></a:xfrm><a:prstGeom prst="chevron"><a:avLst/></a:prstGeom><a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"><a:hueOff val="0"/><a:satOff val="0"/><a:lumOff val="0"/><a:alphaOff val="0"/><a:tint val="100000"/><a:shade val="100000"/><a:satMod val="130000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent1"><a:hueOff val="0"/><a:satOff val="0"/><a:lumOff val="0"/><a:alphaOff val="0"/><a:tint val="50000"/><a:shade val="100000"/><a:satMod val="350000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="16200000" scaled="0"/></a:gradFill><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/><a:satOff val="0"/><a:lumOff val="0"/><a:alphaOff val="0"/></a:schemeClr></a:solidFill><a:prstDash val="solid"/></a:ln></dsp:spPr><dsp:style><a:lnRef idx="1"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fillRef idx="3"><a:scrgbClr r="0" g="0" b="0"/></a:fillRef><a:effectRef idx="2"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_in_drawing_reads_a_direct_grad_fills_stops_and_axis() {
        let tree = RawTree::parse(GRAD_FILL_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];
        assert_eq!(s.off_emu, (-181300, 182575));
        assert_eq!(s.ext_emu, (1208666, 846066));
        assert_eq!(s.prst.as_deref(), Some("chevron"));
        assert_eq!(
            s.fill_span, None,
            "a:gradFill is the direct fill child here -- a:solidFill/\
             a:blipFill/a:gradFill are mutually exclusive"
        );
        assert_eq!(s.fill_image_bytes, None);
        let grad = s.grad_fill.as_ref().expect("the direct a:gradFill parses");
        assert_eq!(grad.stops.len(), 2, "a:gsLst authors exactly two a:gs");
        assert_eq!(grad.stops[0].pos, 0);
        assert_eq!(grad.stops[1].pos, 100_000);
        assert_eq!(
            grad.angle_60000ths, 16_200_000,
            "a:lin@ang verbatim (270 deg, 60000ths clockwise from 3 o'clock)"
        );
        assert_eq!(
            span_text(&s.line_span),
            Some(
                r#"<a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/><a:satOff val="0"/><a:lumOff val="0"/><a:alphaOff val="0"/></a:schemeClr></a:solidFill>"#
            ),
            "the a:ln-nested a:solidFill is unaffected by the fill kind -- and it is              captured WHOLE, the four zero-valued *Off children this real fixture              authors included"
        );
    }

    #[test]
    fn dsp_shapes_in_drawing_reads_the_xfrms_own_rotation() {
        // The same fixture `dsp:sp` as above -- its `a:xfrm` authors
        // rot="5400000" (90 degrees) and no flips.
        let tree = RawTree::parse(GRAD_FILL_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 1);
        assert_eq!(
            shapes[0].rot_60kdeg, 5_400_000,
            "a:xfrm@rot verbatim (90 degrees in 60000ths)"
        );
        assert!(!shapes[0].flip_h);
        assert!(!shapes[0].flip_v);
    }

    #[test]
    fn dsp_shapes_xfrm_rotation_normalizes_and_reads_both_flips() {
        // A negative rot must normalize into [0, 21_600_000) exactly the
        // way an ordinary p:sp's own does (SPEC-04's edge-case row:
        // -5,400,000 -> 16,200,000), and both ST_Boolean spellings of
        // the flips must be accepted.
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm rot="-5400000" flipH="1" flipV="true"><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></dsp:spPr></dsp:sp><dsp:sp><dsp:spPr><a:xfrm flipH="0" flipV="false"><a:off x="5" y="6"/><a:ext cx="7" cy="8"/></a:xfrm></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].rot_60kdeg, 16_200_000, "-5400000 normalizes");
        assert!(shapes[0].flip_h, "flipH=\"1\"");
        assert!(shapes[0].flip_v, "flipV=\"true\"");
        assert_eq!(shapes[1].rot_60kdeg, 0, "no @rot at all -> no rotation");
        assert!(!shapes[1].flip_h, "flipH=\"0\"");
        assert!(!shapes[1].flip_v, "flipV=\"false\"");
    }

    #[test]
    fn dsp_shapes_grad_fill_absent_stays_none_never_fabricated() {
        // A `dsp:sp` whose only fill is a plain `a:solidFill` must not
        // grow a gradient, and one whose `a:gradFill` has a single stop
        // is outside the disclosed two-stop-minimum scope -> still None
        // (the honest pre-existing behavior, not an invented gradient).
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></dsp:spPr></dsp:sp><dsp:sp><dsp:spPr><a:xfrm><a:off x="5" y="6"/><a:ext cx="7" cy="8"/></a:xfrm><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(
            &tree,
            &package,
            drawing_part_name,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(shapes.len(), 2);
        assert!(shapes[0].grad_fill.is_none(), "solidFill is not a gradient");
        assert_eq!(
            span_text(&shapes[0].fill_span),
            Some(r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#)
        );
        assert!(
            shapes[1].grad_fill.is_none(),
            "one stop is below the two-stop minimum this engine resolves"
        );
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

    /// A real `dsp:txBody` bullet is read off the drawing part: the mark
    /// from `a:pPr/a:buChar@char`, the hanging indent from `a:pPr@marL`.
    ///
    /// The body shown here is `Test_Examples/pptx/poi_customGeo.pptx`'s
    /// `ppt/diagrams/drawing10.xml` second `dsp:sp`, trimmed to the two
    /// paragraph properties that matter. Note `char="**"` -- the real
    /// part authors U+2022 **twice**, and PowerPoint's own export paints
    /// one mark, so the first character is the mark (`@char` is a single
    /// character in ECMA's own prose even though its type is a string).
    /// 23 of this corpus's 35 bulleted diagram paragraphs are authored
    /// that way, so it is the common case, not an anomaly.
    #[test]
    fn dsp_txbody_paragraph_reads_its_bu_char_and_mar_l() {
        let xml = br#"<dsp:txBody xmlns:dsp="urn:dsp" xmlns:a="urn:a"><a:bodyPr lIns="90678" anchor="t"/><a:lstStyle/><a:p><a:pPr marL="171450" lvl="1" indent="-171450" algn="l"><a:buChar char="\u{2022}\u{2022}"/></a:pPr><a:r><a:rPr lang="en-US" sz="1700"/><a:t>Introduce new standards</a:t></a:r></a:p></dsp:txBody>"#;
        let xml = String::from_utf8(xml.to_vec())
            .expect("ascii")
            .replace("\\u{2022}", "\u{2022}");
        let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
        let tx = find_first_by_local_name(&tree, tree.root_index(), b"txBody").expect("txBody");
        let paras = read_txbody_paragraphs(
            &tree,
            tx,
            AlignKind::Left,
            100_000,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(paras.len(), 1);
        assert_eq!(
            paras[0].bullet,
            Some(DiagramBullet {
                ch: '\u{2022}',
                mar_l_emu: 171_450,
            }),
            "the drawing part's own mark and hanging indent"
        );
    }

    /// `dsp:txXfrm@rot` is read, and an absent one stays `None` rather
    /// than becoming a zero.
    ///
    /// The distinction is the whole point: `None` means the text rides
    /// the shape's own transform (today's behaviour, and what an
    /// unturned `dsp:sp` wants), while `Some(0)` would be an authored
    /// instruction to cancel the shape's own turn. The values here are
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`'s first
    /// `dsp:sp`, whose shape and text rectangle are both turned
    /// 10800000 -- and whose label PowerPoint sets upright.
    #[test]
    fn dsp_shapes_read_the_text_rectangles_own_rotation() {
        let drawing = |tx_xfrm: &str| {
            format!(
                r#"<dsp:drawing xmlns:dsp="urn:dsp" xmlns:a="urn:a"><dsp:spTree><dsp:sp modelId="{{X}}"><dsp:spPr><a:xfrm rot="10800000"><a:off x="1566730" y="1165"/><a:ext cx="5602582" cy="918921"/></a:xfrm><a:prstGeom prst="homePlate"><a:avLst/></a:prstGeom></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>1- A line</a:t></a:r></a:p></dsp:txBody>{tx_xfrm}</dsp:sp></dsp:spTree></dsp:drawing>"#
            )
        };
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let read = |tx_xfrm: &str| {
            let xml = drawing(tx_xfrm);
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            let s = dsp_shapes_in_drawing(
                &tree,
                &package,
                drawing_part_name,
                &ClrMap::default(),
                &ColorScheme::default(),
            )
            .remove(0);
            (s.text_box_rot_60kdeg, s.rot_60kdeg)
        };
        assert_eq!(
            read(
                r#"<dsp:txXfrm rot="10800000"><a:off x="1566730" y="1165"/><a:ext cx="5602582" cy="918921"/></dsp:txXfrm>"#
            ),
            (Some(10_800_000), 10_800_000),
            "the text rectangle's own turn, beside the shape's"
        );
        assert_eq!(
            read(
                r#"<dsp:txXfrm><a:off x="1566730" y="1165"/><a:ext cx="5602582" cy="918921"/></dsp:txXfrm>"#
            ),
            (None, 10_800_000),
            "an unturned text rectangle authors no @rot and gets no zero"
        );
        assert_eq!(read(""), (None, 10_800_000), "no dsp:txXfrm at all");
    }

    /// `a:bodyPr@vert` is read off a `dsp:txBody`, and only for the two
    /// quarter turns.
    ///
    /// A SmartArt hierarchy turns its narrow spine labels on their side
    /// with `vert="vert270"` -- 88 `dsp:sp` bodies in this corpus do --
    /// and painted upright they overrun their own box into the next
    /// one's.
    #[test]
    fn dsp_shapes_read_body_pr_vert() {
        let body = |vert: &str| {
            format!(
                r#"<dsp:drawing xmlns:dsp="urn:dsp" xmlns:a="urn:a"><dsp:spTree><dsp:sp modelId="{{X}}"><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="300" cy="900"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></dsp:spPr><dsp:txBody><a:bodyPr {vert} anchor="ctr"/><a:lstStyle/><a:p><a:r><a:t>A</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#
            )
        };
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let read = |vert: &str| {
            let xml = body(vert);
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            dsp_shapes_in_drawing(
                &tree,
                &package,
                drawing_part_name,
                &ClrMap::default(),
                &ColorScheme::default(),
            )[0]
                .text_vert
        };
        assert_eq!(read(r#"vert="vert270""#), CellTextDirection::Vert270);
        assert_eq!(read(r#"vert="vert""#), CellTextDirection::Vert);
        assert_eq!(read(""), CellTextDirection::Horz, "absent");
        assert_eq!(
            read(r#"vert="eaVert""#),
            CellTextDirection::Horz,
            "an unmodelled ST_TextVerticalType value stays upright rather \
             than guessing a turn"
        );
    }

    /// `a:pPr/a:spcBef` and `a:pPr/a:spcAft` are read, and `a:lnSpc`'s
    /// own nested `a:spcPct` is NOT mistaken for either.
    ///
    /// All three wrappers hold the same `CT_TextSpacing` child, and a
    /// `dsp:txBody` paragraph authors all three at once, so a reader
    /// that searched descendants rather than direct children would read
    /// the line height as a paragraph gap. The values are
    /// `poi_customGeo.pptx`'s `drawing10.xml` verbatim.
    #[test]
    fn dsp_txbody_paragraph_reads_spc_bef_and_spc_aft_not_ln_spc() {
        let xml = br#"<dsp:txBody xmlns:dsp="urn:dsp" xmlns:a="urn:a"><a:bodyPr/><a:lstStyle/><a:p><a:pPr marL="171450" algn="l"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPct val="0"/></a:spcBef><a:spcAft><a:spcPct val="15000"/></a:spcAft></a:pPr><a:r><a:t>x</a:t></a:r></a:p><a:p><a:pPr><a:spcAft><a:spcPts val="600"/></a:spcAft></a:pPr><a:r><a:t>y</a:t></a:r></a:p><a:p><a:pPr/><a:r><a:t>z</a:t></a:r></a:p><a:p><a:pPr><a:lnSpc><a:spcPts val="2100"/></a:lnSpc></a:pPr><a:r><a:t>w</a:t></a:r></a:p></dsp:txBody>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let tx = find_first_by_local_name(&tree, tree.root_index(), b"txBody").expect("txBody");
        let paras = read_txbody_paragraphs(
            &tree,
            tx,
            AlignKind::Left,
            100_000,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(paras.len(), 4);
        assert_eq!(paras[0].space_before, Some(PctOrPts::Pct(0)));
        assert_eq!(
            paras[0].space_after,
            Some(PctOrPts::Pct(15_000)),
            "the 15% gap, not the 90% a:lnSpc sitting beside it"
        );
        assert_eq!(
            paras[0].line_spacing_pct1000, 90_000,
            "and a:lnSpc still reads as the line height it is"
        );
        assert_eq!(
            paras[1].space_after,
            Some(PctOrPts::Pts(600)),
            "the a:spcPts arm of the same choice group"
        );
        assert_eq!(paras[1].space_before, None, "absent, never fabricated");
        assert_eq!((paras[2].space_before, paras[2].space_after), (None, None));
        // `a:lnSpc/a:spcPts` is an exact line height (hundredths of a point), apart from the percentage.
        assert_eq!(paras[3].line_spacing_exact_pts100, Some(2100));
        assert_eq!(
            paras[3].line_spacing_pct1000, 100_000,
            "the default stands in for the percentage"
        );
        assert_eq!(
            paras[0].line_spacing_exact_pts100, None,
            "a percentage is not an exact height"
        );
    }

    /// An unbulleted `dsp:txBody` paragraph stays unbulleted. Every
    /// diagram header box in this corpus is one (46 of them author an
    /// explicit `a:buNone`, the rest nothing at all), so a reader that
    /// fabricated a mark would put one in front of every SmartArt label
    /// in the corpus.
    #[test]
    fn dsp_txbody_paragraph_without_bu_char_has_no_bullet() {
        let xml = br#"<dsp:txBody xmlns:dsp="urn:dsp" xmlns:a="urn:a"><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr lvl="0" algn="ctr"><a:buNone/></a:pPr><a:r><a:rPr sz="1700" b="1"/><a:t>2010-2011</a:t></a:r></a:p><a:p><a:pPr algn="ctr"/><a:r><a:t>no pPr bullet at all</a:t></a:r></a:p></dsp:txBody>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let tx = find_first_by_local_name(&tree, tree.root_index(), b"txBody").expect("txBody");
        let paras = read_txbody_paragraphs(
            &tree,
            tx,
            AlignKind::Left,
            100_000,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].bullet, None, "an explicit a:buNone");
        assert_eq!(paras[1].bullet, None, "no bullet element at all");
    }

    /// A `dsp:sp` fill's `a:hueOff`/`a:satOff` reach the resolver, in
    /// document order and in their own units.
    ///
    /// PowerPoint's SmartArt colour rules recolour one base scheme slot
    /// per node with a `hueOff`/`satOff`/`lumOff` triple rather than
    /// naming a different slot, so a reader that skips two of the three
    /// paints **every node of a diagram the same colour**. That is
    /// exactly what `Test_Examples/pptx/poi_customGeo.pptx` slide 47
    /// showed: four body panels, four different authored triples, one
    /// resolved colour.
    ///
    /// The triple here is that deck's fourth node's, verbatim, and the
    /// base is written as a literal `a:srgbClr` of the deck's own
    /// `accent5` so this stays a test of the *reader* with no theme to
    /// build. It lands on that deck's own `accent6` -- see
    /// `xenon_layout::color`'s own
    /// `hue_off_and_sat_off_walk_powerpoints_own_accent_cycle` for why
    /// that is a unit pin rather than a snapshot.
    #[test]
    fn dsp_fill_hue_off_and_sat_off_reach_the_resolver() {
        let span = br#"<a:solidFill><a:srgbClr val="4BACC6"><a:hueOff val="-9933876"/><a:satOff val="39811"/><a:lumOff val="8628"/><a:alphaOff val="0"/></a:srgbClr></a:solidFill>"#;
        let got = resolve_diagram_color_span(span, &ClrMap::default(), &ColorScheme::default())
            .expect("an srgb base needs no theme");
        assert_eq!(
            (got.r, got.g, got.b, got.a),
            (0xF7, 0x96, 0x46, 255),
            "accent5 offset onto accent6 by the authored triple"
        );
    }

    /// A `homePlate` drawing shape's text box loses half the point's depth on its pointed side, in the PAGE's frame: a half turn carries the point (and so
    /// the inset) to the left, the way `GeomLec1` slide 9's four boxes are authored (`a:xfrm rot="10800000"`, `dsp:txXfrm` the shape's own box). Any
    /// other turn, and any other preset, keeps the layout engine's rectangle.
    #[test]
    fn a_home_plates_text_box_is_inset_on_its_pointed_side_in_the_pages_frame() {
        let off = (1_190_278, 2_090_747);
        let ext = (5_918_736, 1_271_063);
        let plate = PathKind::HomePlate { adj: 50_000 };
        // The third box of `GeomLec1` slide 9: ss = 1271063, so the point is 635531.5 deep and the rect loses 317766 of it.
        let turned = home_plate_text_box(plate, off, ext, 10_800_000, false, Some((off, ext)));
        assert_eq!(
            turned,
            Some(((off.0 + 317_766, off.1), (ext.0 - 317_766, ext.1)))
        );
        // Pointing right: the right edge comes in instead.
        let upright = home_plate_text_box(plate, off, ext, 0, false, Some((off, ext)));
        assert_eq!(upright, Some((off, (ext.0 - 317_766, ext.1))));
        // A flip puts the point on the other side, and a half turn on top of it puts it back.
        let flipped = home_plate_text_box(plate, off, ext, 0, true, Some((off, ext)));
        assert_eq!(flipped, turned);
        let both = home_plate_text_box(plate, off, ext, 10_800_000, true, Some((off, ext)));
        assert_eq!(both, upright);
        // No `dsp:txXfrm`: the shape's own box is the one that loses it.
        assert_eq!(
            home_plate_text_box(plate, off, ext, 10_800_000, false, None),
            turned
        );
        // A text rectangle the layout engine already pulled in further keeps its own edge.
        let inner = ((off.0 + 400_000, off.1), (ext.0 - 600_000, ext.1));
        assert_eq!(
            home_plate_text_box(plate, off, ext, 10_800_000, false, Some(inner)),
            Some(inner)
        );
        // A quarter turn, or another preset: untouched.
        assert_eq!(
            home_plate_text_box(plate, off, ext, 5_400_000, false, Some((off, ext))),
            Some((off, ext))
        );
        assert_eq!(
            home_plate_text_box(
                PathKind::Rect,
                off,
                ext,
                10_800_000,
                false,
                Some((off, ext))
            ),
            Some((off, ext))
        );
    }
}
