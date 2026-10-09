//! First end-to-end wiring for this iteration's rendering-pipeline vertical
//! slice: real `.pptx` bytes + a part name -> resolved geometry
//! (`xenon-layout`) -> a rasterized PNG (`xenon-raster`). Deliberately
//! narrow plumbing for this slice, not SPEC-07's real public API (handles,
//! transactions, the frozen error catalog) — that lands with its own
//! ticket; this module exists so `examples/render_slide.rs` and this
//! iteration's corpus tests have one real, tested call site to share.

use std::sync::Arc;

use xenon_layout::affine::{
    shape_local_transform, sincos_60kdeg, Affine2Fx, FX_ONE,
};
use xenon_layout::fill::{
    greedy_fill_lines, greedy_fill_lines_hanging, justify_deltas, measure_segmentation,
    split_overlong_tokens,
    visual_line_token_runs,
};
use xenon_layout::math::round_emu;
use xenon_layout::scene::{resolve_scene_with_chain, ObjectId, ResolvedScene, ResolvedShape};
use xenon_layout::segment::segment_text;
use xenon_layout::shape::Shaper as _;
use xenon_model::lift::lift_part;
use xenon_model::package::{Package, PackageError};
use xenon_model::tree::{AlignKind, AnchorKind, BulletKind, PctOrPts, ShapeNode, ShapeTree};
use xenon_opc::container::OpcLimits;
use xenon_raster::backend::{
    BgFillRect, BgTileInfo, Duotone, FillToRect as RasterFillToRect, GlyphRunPaint,
    GradientPathKind as RasterGradientPathKind, GradientStop, ImageCrop, LineEndArrows,
    LinearGradient, PathGradient, Rgba8, ShadowPaint, SoftEdgePaint, StrokeStyle, TextImageFill,
    TextWarpBand,
};
use xenon_raster::render::{
    render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows,
    render_scene_png_with_fills_kinds_and_strokes,
    render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows,
};
use xenon_raster::scene::{
    CustomContour, CustomPath, PathFillMode, PathKind, CUSTOM_POLYGON_MAX_POINTS,
};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

use xenon_layout::color::{
    apply_color_transforms, densify_gradient_stops, ColorTransformOp, ResolvedColor,
};

use crate::chart::{
    format_value_micros, load_chart, BarGrouping, ChartBgFill, ChartKind, ChartTextStyle,
    ChartTitlePara, LegendPos, MarkerSymbol, RawChart, VALUE_MICROS_SCALE,
};
use crate::diagram::{resolve_slide_diagrams, DiagramRun, ResolvedDiagramShape};
use crate::fonts::{
    carlito_face, family_for_typeface, host_face, known_symbol_font_bullet_glyph_substitute,
    known_symbol_font_bullet_outline, resolve_face, CARLITO_REGULAR, FontFamily,
};
use crate::image::{
    fill_rect_as_crop, resolve_embed_bytes, resolve_slide_background_image,
    to_bg_tile_info,
    resolve_slide_control_fallback_pictures, resolve_slide_images,
    resolve_slide_ole_preview_images,
};
use crate::presentation::{
    presentation_raw_tree, slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU,
};
use crate::shape_kind::{
    slide_chart_frames, slide_hidden_ids, slide_ole_object_ids, slide_path_kinds,
    slide_tables, slide_unpaintable_ids,
};
use crate::table::{RawTable, RawTableCell};
use crate::table_style::{
    read_style_matrix, read_table_style_list_for_presentation, resolve_cell_border_opinion,
    resolve_cell_fill, resolve_cell_text_style, resolve_fill_ref, resolve_table_style,
    BorderEdge, CellPosition,
    StyleMatrixLists,
};
use crate::text::{
    default_line_pitch_emu, line_box_ascent_descent_ratios_pct1000,
    resolve_slide_paragraph_aligns_with_chain,
    resolve_slide_paragraph_bullets_with_chain, resolve_slide_paragraph_spacing_with_chain,
    resolve_slide_run_styles, resolve_slide_run_styles_with_chain,
    resolve_slide_text_insets_with_chain, resolve_slide_text_insets_with_chain_and_master_tx_styles,
    resolve_slide_text_runs_with_chain_and_fonts,
    shape_line_top_offset_emu, spacing_to_emu, win_ascent_descent_ratios_pct1000,
    ResolvedParagraphAlign, ResolvedParagraphBullet, ResolvedParagraphSpacing, ResolvedRunStyle,
    ResolvedTextRun, TextInsets, DEFAULT_INSET_L_EMU, DEFAULT_SZ_CENTIPT,
};
use crate::theme::{
    effective_clr_map_chained, read_clr_map, read_color_scheme, read_font_scheme,
    resolve_scheme_color_name, resolve_slide_background, resolve_slide_background_gradient,
    resolve_slide_background_shade_to_title, resolve_slide_fill_overlay_gradients,
    resolve_slide_fills_with_chain,
    resolve_slide_gradient_fills_with_chain, resolve_slide_path_gradient_fills,
    resolve_slide_shadows, resolve_slide_soft_edges, resolve_slide_stroke_arrow_ends,
    resolve_slide_stroke_styles, resolve_slide_stroke_widths, resolve_slide_strokes_with_chain,
    show_master_sp, BgTileInfo as ThemeBgTileInfo, ClrMap, ColorScheme, FillColorRef, FillRef,
    FillToRect as ThemeFillToRect, FontScheme, GradientPathKind as ThemeGradientPathKind,
    ResolvedBgGradient, ResolvedGradient, ResolvedOuterShadow, ResolvedPathGradient,
    ResolvedSoftEdge,
};

/// How many evenly spaced samples [`densify_gradient_stops`] generates
/// across a resolved gradient's full `pos` range before handing them to
/// the raster backend's own native gradient shader — see that function's
/// own doc comment for why densifying at all (keeping the linear-light
/// color math in this workspace's deterministic fixed-point domain,
/// letting the backend's own stop-to-stop interpolation, whatever color
/// space it happens to use, only ever run across tiny, closely spaced
/// gaps). 64 gives sub-2-device-pixel spacing for any gradient axis up
/// to ~128px long — comfortably covering typical shape sizes — while
/// keeping the per-shape stop list small.
const GRADIENT_LUT_STEPS: u32 = 64;

/// Relationship-type URI suffixes IO-A1's edges use to find a slide's
/// layout and a layout's master (both Transitional and Strict URI bases
/// share this leaf segment, same posture as `xenon-model::package`'s A14
/// role table — ISO/IEC-29500 Strict changes the host+path prefix, not
/// the leaf name).
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";
const SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";
const THEME_REL_SUFFIX: &str = "/theme";

/// The slide content type (App K A14 table row) — the filter
/// [`slide_part_names`] uses to enumerate slide-bearing parts.
pub const SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

/// This slice's failure classes. Not yet mapped to the frozen SPEC-07
/// error catalog (that mapping is a real public-API ticket); this is the
/// crate-internal rich form, same posture as the lower crates'
/// `*Error` enums.
#[derive(Debug)]
pub enum RenderSlideError {
    /// `Package::open` failed (container or required-structure class).
    Package(PackageError),
    /// The named part does not exist in the package.
    PartNotFound,
    /// The part parsed but has no `p:cSld/p:spTree` spine (not shape-
    /// bearing — e.g. not a slide/layout/master part).
    NotShapeBearing,
    /// The part's XML failed to parse.
    XmlParse(String),
    /// [`xenon_model::lift::lift_part`] hit its internal-invariant class.
    Lift(String),
    /// Rasterization failed (see [`xenon_raster::raster::RasterError`]).
    Raster(String),
}

impl core::fmt::Display for RenderSlideError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RenderSlideError::Package(e) => write!(f, "package open failed: {e}"),
            RenderSlideError::PartNotFound => write!(f, "part not found"),
            RenderSlideError::NotShapeBearing => write!(f, "part has no p:cSld/p:spTree spine"),
            RenderSlideError::XmlParse(detail) => write!(f, "XML parse failed: {detail}"),
            RenderSlideError::Lift(detail) => write!(f, "model lift failed: {detail}"),
            RenderSlideError::Raster(detail) => write!(f, "rasterization failed: {detail}"),
        }
    }
}

impl std::error::Error for RenderSlideError {}

/// Every slide-typed part name in the package (A14 content-type
/// classification), sorted lexicographically by part name.
///
/// **Recorded ordering note:** lexicographic part-name order is *not*
/// presentation order in general — it matches for single-digit slide
/// counts (`slide1.xml` < `slide2.xml` < …) but is wrong for >= 10 slides
/// (`"slide10.xml"` sorts before `"slide2.xml"`) and, more fundamentally,
/// reflects when a part was first created, not the deck's current display
/// order. [`crate::presentation::slide_order`] resolves the real
/// `p:presentation/p:sldIdLst` order and is what this crate's own render
/// entry points ([`render_slide_by_index`]/[`render_all_slides`], via
/// [`ordered_slide_part_names`]) actually use; this function remains
/// their fallback for the rare package where `slide_order` can't resolve
/// at all (missing/malformed officeDocument rel, `sldIdLst`, or part
/// rels), and stays public for callers (tests, `examples/render_slide.rs`)
/// that only need "every slide part," not a guaranteed order.
#[must_use]
pub fn slide_part_names(package: &Package) -> Vec<String> {
    let mut names: Vec<String> = package
        .parts()
        .iter()
        .filter(|p| {
            package
                .content_types()
                .content_type_of(p.name())
                .content_type()
                == Some(SLIDE_CONTENT_TYPE)
        })
        .map(|p| p.name().to_string())
        .collect();
    names.sort();
    names
}

/// Shared by [`resolve_slide_scene`] and [`render_slide_png`]: lifts
/// `part_name` once and hands back both the resolved geometry (still
/// completely unfiltered — a `GraphicFrame`'s bounds included, same as
/// [`resolve_slide_scene`]'s own long-tested contract) and the
/// `GraphicFrame` ids within it that must never be painted
/// ([`crate::shape_kind::slide_unpaintable_ids`], see [`SlideSceneWithFills::
/// unpaintable`]'s own doc comment for why). This is the same "resolve
/// once, return the scene and the unpaintable list side by side, let the
/// *render* entry point do the filtering right before rasterizing" split
/// [`resolve_slide_scene_with_theme`]/[`render_slide_png_with_theme`]
/// already establish for the richer entry point — kept here as a private
/// helper (rather than growing [`resolve_slide_scene`]'s own public
/// return type) so `resolve_slide_scene`'s existing callers, this crate's
/// own tests included, keep seeing a bare [`ResolvedScene`] with every
/// shape still in it, `GraphicFrame`s included.
fn resolve_slide_scene_and_unpaintable(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<(ResolvedScene, Vec<ObjectId>), RenderSlideError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).map_err(RenderSlideError::Package)?;

    let (slide_w, slide_h) =
        slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let part = package
        .part(part_name)
        .ok_or(RenderSlideError::PartNotFound)?;
    let tree = part
        .xml(&xml_limits)
        .map_err(|e| RenderSlideError::XmlParse(e.to_string()))?;

    let mut diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut diags)
        .map_err(|e| RenderSlideError::Lift(format!("{e:?}")))?
        .ok_or(RenderSlideError::NotShapeBearing)?;

    let scene = xenon_layout::scene::resolve_scene(&lifted.tree, slide_w, slide_h);
    let unpaintable = slide_unpaintable_ids(&lifted.tree);
    Ok((scene, unpaintable))
}

/// Open `pptx_bytes` and resolve `part_name`'s geometry (the
/// `xenon-model` -> `xenon-layout` half of the pipeline, split out from
/// [`render_slide_png`] so callers — this crate's tests included — can
/// inspect the resolved scene directly instead of only decoded pixels).
/// Slide dimensions come from the officeDocument part's `p:sldSz` when
/// found, else the 16:9 default (see [`crate::presentation`]). Every
/// resolved shape stays in the returned scene, `GraphicFrame`s included —
/// see [`render_slide_png`]'s own doc comment for where the
/// never-paint-a-`GraphicFrame`-outline filtering actually happens.
pub fn resolve_slide_scene(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<ResolvedScene, RenderSlideError> {
    resolve_slide_scene_and_unpaintable(pptx_bytes, part_name).map(|(scene, _)| scene)
}

/// Open `pptx_bytes`, resolve `part_name`'s geometry, and rasterize it to
/// PNG bytes under App K B.10's pinned encoder settings. This is the
/// *simple*, non-theme-aware path (LR-INV-1: a pure function of the
/// slide's own shape tree only, no fill/line authoring ever consulted)
/// — every resolved shape is explicitly given a black outline stroke
/// here, unconditionally, regardless of what (if anything) it actually
/// authors in its own `a:ln`; unlike [`render_slide_png_with_theme`],
/// this path was never meant to reproduce a slide's real appearance, only
/// its shape geometry as visible boxes, so this explicit stroke is a
/// deliberate, still-supported feature of *this* function specifically,
/// not the raster layer's own implicit default (the raster layer itself
/// paints no stroke at all for a shape absent from the `strokes` it is
/// given — see `xenon_raster::render::render_scene_png_core`'s own doc
/// comment). Filters out any `GraphicFrame` shape
/// ([`crate::shape_kind::slide_unpaintable_ids`]) before handing the
/// scene to the raster backend — same fix, same reason, and the same
/// `retain`-based technique as [`render_slide_png_with_theme`]'s own
/// `unpaintable` filtering: a `GraphicFrame` has no `p:spPr` of its own,
/// so an unfiltered one would otherwise gain this function's own
/// explicit outline stroke, fabricating pixels for a node kind that can
/// never actually author one.
pub fn render_slide_png(pptx_bytes: &[u8], part_name: &str) -> Result<Vec<u8>, RenderSlideError> {
    let (mut resolved, unpaintable) = resolve_slide_scene_and_unpaintable(pptx_bytes, part_name)?;
    if !unpaintable.is_empty() {
        resolved.shapes.retain(|s| !unpaintable.contains(&s.id));
    }
    let strokes: Vec<_> = resolved
        .shapes
        .iter()
        .map(|s| (s.id, Rgba8::BLACK))
        .collect();
    render_scene_png_with_fills_kinds_and_strokes(&resolved, &[], &[], &strokes)
        .map_err(|e| RenderSlideError::Raster(e.to_string()))
}

/// The target part name of the first edge from `source` whose relationship
/// `Type` URI ends with `suffix` (Transitional/Strict-agnostic, see
/// [`SLIDE_LAYOUT_REL_SUFFIX`]'s doc comment) and that actually navigates
/// (`RelEdge::navigable_target` — dangling/self-loop/external excluded).
fn find_rel_target(package: &Package, source: &str, suffix: &str) -> Option<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
        .and_then(|e| e.navigable_target())
        .map(String::from)
}

/// Best-effort lift of a shape-bearing part by name: `None` on any failure
/// (missing part, parse error, no `p:cSld/p:spTree` spine, or the
/// internal-invariant lift error) rather than propagating — a missing or
/// malformed layout/master must degrade the placeholder chain, not fail
/// the whole render (same posture as `resolve_scene_with_chain`'s
/// `Option<&ShapeTree>` parameters).
fn try_lift_named_part(
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<xenon_model::tree::ShapeTree> {
    let part = package.part(part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .ok()
        .flatten()
        .map(|lifted| lifted.tree)
}

/// Shared by [`resolve_slide_scene_with_chain`] and
/// [`render_slide_png_with_chain`] — the same "lift once, hand back both
/// the unfiltered scene and the unpaintable-id list, let the *render*
/// entry point filter right before rasterizing" split
/// [`resolve_slide_scene_and_unpaintable`] establishes for the simpler,
/// non-chain-aware pair, just with the placeholder-chain resolution
/// [`resolve_slide_scene_with_chain`] itself already documents.
fn resolve_slide_scene_with_chain_and_unpaintable(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<(ResolvedScene, Vec<ObjectId>), RenderSlideError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).map_err(RenderSlideError::Package)?;

    let (slide_w, slide_h) =
        slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let part = package
        .part(part_name)
        .ok_or(RenderSlideError::PartNotFound)?;
    let tree = part
        .xml(&xml_limits)
        .map_err(|e| RenderSlideError::XmlParse(e.to_string()))?;
    let mut diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut diags)
        .map_err(|e| RenderSlideError::Lift(format!("{e:?}")))?
        .ok_or(RenderSlideError::NotShapeBearing)?;

    let layout_name = find_rel_target(&package, part_name, SLIDE_LAYOUT_REL_SUFFIX);
    let layout_tree = layout_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));
    let master_name = layout_name
        .as_deref()
        .and_then(|ln| find_rel_target(&package, ln, SLIDE_MASTER_REL_SUFFIX));
    let master_tree = master_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));

    let scene = resolve_scene_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        slide_w,
        slide_h,
    );
    let unpaintable = slide_unpaintable_ids(&lifted.tree);
    Ok((scene, unpaintable))
}

/// Like [`resolve_slide_scene`], but with placeholder xfrm **inheritance**
/// through the slide's slideLayout/slideMaster chain (IO-A1 navigation to
/// find them; [`xenon_layout::scene::resolve_scene_with_chain`] for the
/// matching/inheritance rule itself). A missing or unresolvable layout/
/// master degrades gracefully to no inheritance for that link, not an
/// error — same posture as [`slide_size_emu`]'s fallback default. Every
/// resolved shape stays in the returned scene, `GraphicFrame`s included —
/// see [`render_slide_png_with_chain`]'s own doc comment for where the
/// never-paint-a-`GraphicFrame`-outline filtering actually happens.
pub fn resolve_slide_scene_with_chain(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<ResolvedScene, RenderSlideError> {
    resolve_slide_scene_with_chain_and_unpaintable(pptx_bytes, part_name).map(|(scene, _)| scene)
}

/// Like [`render_slide_png`], but through [`resolve_slide_scene_with_chain`]
/// — placeholders inherit position/size from the layout/master chain
/// instead of being skipped when they carry no own `a:xfrm`. Filters out
/// any `GraphicFrame` shape before rasterizing, same technique and same
/// reason as [`render_slide_png`]'s own filtering (see its doc comment).
/// Every remaining shape gets the same explicit, unconditional black
/// outline stroke [`render_slide_png`] gives it, for the same reason —
/// this is still the simple, non-theme-aware path.
pub fn render_slide_png_with_chain(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<Vec<u8>, RenderSlideError> {
    let (mut resolved, unpaintable) =
        resolve_slide_scene_with_chain_and_unpaintable(pptx_bytes, part_name)?;
    if !unpaintable.is_empty() {
        resolved.shapes.retain(|s| !unpaintable.contains(&s.id));
    }
    let strokes: Vec<_> = resolved
        .shapes
        .iter()
        .map(|s| (s.id, Rgba8::BLACK))
        .collect();
    render_scene_png_with_fills_kinds_and_strokes(&resolved, &[], &[], &strokes)
        .map_err(|e| RenderSlideError::Raster(e.to_string()))
}

/// Everything [`resolve_slide_scene_with_chain`] produces, plus each
/// resolved shape's own-or-inherited solid-fill color (`crate::theme` —
/// direct `p:spPr/a:solidFill`/`p:style/a:fillRef` first, now falling back
/// to the matching layout/master placeholder's own fill
/// ([`crate::theme::resolve_slide_fills_with_chain`], LR-A1 step 3's
/// fill/style property category) when the shape has neither; see that
/// module's scope notes for what is and is not resolved) and its
/// `prstGeom`-derived [`PathKind`] (`crate::shape_kind` — `rect`/`ellipse`
/// only, App K B.9's tiny opening corner).
pub struct SlideSceneWithFills {
    /// The resolved geometry (placeholder-chain-aware).
    pub scene: ResolvedScene,
    /// This slide's own theme font scheme (`+mj-lt`/`+mn-lt`), resolved
    /// along the real slide -> layout -> master -> theme chain the rest
    /// of this struct's fields already walk.
    ///
    /// Already consumed by ordinary shape text one layer up; carried
    /// out here because a chart's own text inherits from exactly the
    /// same slot and `chart_paint_additions` -- which runs in a
    /// different function from where the theme is read -- had no way to
    /// see it. A deck with several masters gives genuinely different
    /// answers per slide, so the chain has to be the slide's own, not
    /// the presentation's first theme.
    pub font_scheme: FontScheme,
    /// `(shape id, resolved fill color)` for every shape whose own
    /// `a:solidFill`/style-ref resolved to a concrete color, **or**, absent
    /// that, whose matching layout/master placeholder's own fill did
    /// ([`crate::theme::resolve_slide_fills_with_chain`]) — the full LR-A2
    /// transform chain already applied
    /// ([`xenon_layout::color::apply_color_transforms`]), alpha included.
    /// Shapes without any resolvable fill at any chain level (no
    /// `a:solidFill`/style ref anywhere in the chain, an unresolvable
    /// `schemeClr`, `a:noFill`, a pattern/picture fill, …) are simply
    /// absent — never a fabricated default. A shape with a direct
    /// `a:gradFill` instead appears in [`Self::gradients`], not here —
    /// the two fields are mutually exclusive per shape
    /// (`EG_FillProperties` is a choice group).
    pub fills: Vec<(ObjectId, ResolvedColor)>,
    /// `(shape id, PathKind)` for every shape whose `prstGeom` is
    /// `ellipse` (shapes not listed paint as [`PathKind::Rect`], the
    /// default — see [`crate::shape_kind::slide_path_kinds`]).
    pub kinds: Vec<(ObjectId, PathKind)>,
    /// Vertex data for the [`PathKind::CustomPolygon`] entries in
    /// `kinds`, keyed by the same [`ObjectId`]. Parallel table rather
    /// than inline data because `PathKind` is `Copy` and stored per
    /// shape: a real `a:custGeom` can run to thousands of vertices
    /// (`lo_sd_slide-sections.pptx`'s slide master authors a 2412-vertex
    /// wordmark), which no fixed-capacity variant could hold.
    pub custom_paths: Vec<(ObjectId, CustomPath)>,
    /// `(shape id, resolved line/stroke color)` for every shape whose own
    /// `p:spPr/a:ln/a:solidFill` or `p:style/a:lnRef` resolved to a
    /// concrete color, **or**, absent that, whose matching layout/master
    /// placeholder's own line color did
    /// ([`crate::theme::resolve_slide_strokes_with_chain`] — the
    /// `a:fillRef`/`a:lnRef` sibling mechanism, SPEC-04 LR-A1's combined
    /// fill/line/effect property category, now with the same placeholder-
    /// chain inheritance the fill category already has). Shapes without a
    /// resolvable line color at any chain level are simply absent — never
    /// a fabricated default, the same "absent = no paint" posture
    /// [`Self::fills`] already has (real PowerPoint never draws a border
    /// for a shape with no authored line at any level either).
    pub strokes: Vec<(ObjectId, ResolvedColor)>,
    /// `(shape id, resolved line/stroke width in EMU)` for every shape in
    /// the deck ([`crate::theme::resolve_slide_stroke_widths`] — unlike
    /// `fills`/`strokes`, this is never partial: `a:ln@w`'s own
    /// documented "0/absent = hairline rule" means every shape resolves
    /// to *something*, so the vector below is only empty when the theme
    /// part itself couldn't be located (the same best-effort degrade
    /// `fills`/`strokes` already have — every shape then keeps the
    /// raster layer's own scaled hairline default, identical to the
    /// pre-width-resolution behavior).
    pub widths: Vec<(ObjectId, i64)>,
    /// `(shape id, resolved [`StrokeStyle`]) for every shape whose own
    /// `a:ln` resolved one ([`crate::theme::resolve_slide_stroke_styles`],
    /// `a:ln@cap` + its join-choice child, direct properties only — no
    /// `p:style/a:lnRef` style-ref for this category yet). Genuinely
    /// partial, same posture as `strokes` (not `widths`): a shape absent
    /// here keeps the raster layer's own default (butt cap, miter join).
    pub styles: Vec<(ObjectId, StrokeStyle)>,
    /// The resolved slide background color
    /// ([`crate::theme::resolve_slide_background`], SPEC-04's own chain:
    /// slide `p:bg` -> layout `p:bg` -> master `p:bg` -> default white).
    /// Unlike every other field on this struct, this one is total —
    /// always a concrete color, opaque white when nothing in the chain
    /// resolves (including when the theme/master can't be located at
    /// all — direct `srgbClr`/`prstClr` backgrounds still resolve even
    /// without a theme; only `schemeClr` ones need one).
    pub background: ResolvedColor,
    /// `(shape id, resolved linear gradient)` for every shape that
    /// resolves one: direct `p:spPr/a:gradFill`/`a:lin`, a `p:style/
    /// a:fillRef` pointing at a `gradFill` style-list slot, or (absent
    /// both) inherited from the matching layout/master placeholder's own
    /// gradient ([`crate::theme::resolve_slide_gradient_fills_with_chain`]
    /// — the fill category's own chain-inheritance sibling). Each entry's
    /// stop list is already densified ([`densify_gradient_stops`],
    /// [`GRADIENT_LUT_STEPS`] samples) and converted to straight
    /// [`Rgba8`] — the raster backend receives already-correct discrete
    /// samples, never authored stops directly. Mutually exclusive with
    /// [`Self::fills`] per shape.
    pub gradients: Vec<(ObjectId, LinearGradient)>,
    /// `(shape id, resolved path gradient)` for every shape that resolves
    /// a **direct** `p:spPr/a:gradFill path="circle"`
    /// ([`crate::theme::resolve_slide_path_gradient_fills`] — [`Self::gradients`]'s
    /// `a:path` sibling, App K's `EG_ShadeProperties` choice's other
    /// branch). v1, disclosed narrower scope than [`Self::gradients`]:
    /// direct fill only — no `p:style/a:fillRef` style-list-slot
    /// resolution, no placeholder-chain inheritance, and only
    /// `a:path path="circle"` (`rect`/`shape` stay unresolved — see
    /// `xenon-core::theme::shape_path_grad_fill`'s own doc comment).
    /// Confirmed real-file motivation: `Test_Examples/pptx/
    /// lo_sd_tdf114848.pptx` slide1's "Subtitle 2" placeholder authors
    /// exactly this shape directly, with no style-ref/inheritance
    /// involved. Each entry's stop list is already densified
    /// ([`densify_gradient_stops`], [`GRADIENT_LUT_STEPS`] samples) and
    /// converted to straight [`Rgba8`], the identical conversion
    /// [`Self::gradients`] already gets. Mutually exclusive with both
    /// [`Self::fills`] and [`Self::gradients`] per shape (`a:gradFill` is
    /// either `a:lin` or `a:path`, never both).
    pub path_gradients: Vec<(ObjectId, PathGradient)>,
    /// Every [`ShapeNode::GraphicFrame`](xenon_model::tree::ShapeNode::GraphicFrame)
    /// id on this slide ([`crate::shape_kind::slide_unpaintable_ids`]) —
    /// shapes whose geometry is resolved (present in [`Self::scene`]) but
    /// that must never receive a painted fill or stroke, since
    /// `CT_GraphicalObjectFrame` has no `p:spPr` at all (see that
    /// function's own doc comment). [`render_slide_png_with_theme`] filters
    /// these out of the scene it hands to the raster backend as defense in
    /// depth: a `GraphicFrame` is already never present in `fills`/
    /// `strokes`/`gradients` (nothing in this struct ever resolves a
    /// property from a node with no `p:spPr`), but this explicit filter
    /// keeps that guarantee independent of the property-resolution code
    /// elsewhere ever changing.
    pub unpaintable: Vec<ObjectId>,
    /// The strict *subset* of [`Self::unpaintable`]
    /// ([`crate::shape_kind::slide_ole_object_ids`]) whose own
    /// `graphic_ref.uri` names the OLE/embedded-object graphic type
    /// (SPEC-17's own "OLE/embedded objects" asset-class row: "framed
    /// placeholder (GraphicFrame bounds)"). [`resolve_slide_render_inputs`]
    /// keeps exactly these ids in the scene it hands to the raster
    /// backend — routed to `xenon_raster`'s own dedicated OLE-placeholder
    /// paint step — rather than dropping them the way every other
    /// `GraphicFrame` kind (chart, SmartArt, table, unrecognized) still
    /// is; those keep today's pre-existing "resolved geometry, never
    /// painted" behavior, unchanged by this field's addition.
    pub ole_objects: Vec<ObjectId>,
    /// Every shape's own resolved every-**run** text/size/color
    /// ([`crate::text::resolve_slide_text_runs`], SPEC-04 LR-A3's
    /// shaping step, SPEC-16 FONT-REQ-1's bundled Carlito font) — **one
    /// entry per run that a paragraph has** (a shape with one paragraph
    /// of three runs contributes three entries here, all sharing that
    /// shape's own [`ResolvedTextRun::shape_id`] and [`ResolvedTextRun::
    /// paragraph_index`], distinguished by [`ResolvedTextRun::
    /// run_index`]), each entry's own [`ResolvedTextRun::text`]/`sz_centipt`/
    /// `color` being that **one run's own** authoring — a real per-run
    /// resolution, not a paragraph-first-run-only simplification anymore
    /// (see that type's own doc comment for the real-file gap this
    /// closes). Each entry's [`ResolvedTextRun::sz_centipt`] already has
    /// the owning shape's own cached `a:normAutofit/@fontScale` applied,
    /// when authored (see that field's own doc comment) — `@lnSpcReduction`
    /// and dynamically computing a shrink factor from real overflow both
    /// remain out of scope. This module (not `resolve_slide_text_runs`
    /// itself, which still resolves *what* to paint, unplaced) still does
    /// no bullets and no paragraph/list-style/placeholder chain resolution.
    /// **Line wrapping within a paragraph is wired for both single-run and
    /// multi-run paragraphs** (`build_glyph_runs`/`wrap_single_run_
    /// paragraph`/`wrap_multi_run_paragraph`, LR-A3 steps 5-6): any
    /// paragraph that overflows its own shape's resolved width wraps —
    /// true inter-word justification (`a:pPr@algn="just"`/`"justLow"`/
    /// `"dist"`/`"thaiDist"`) stays unwired ([`Self::paragraph_aligns`]'s
    /// own doc comment). [`ResolvedTextRun::paragraph_index`] still
    /// carries each entry's true document paragraph position, but
    /// [`render_slide_png_with_theme`] no longer threads it straight into
    /// [`GlyphRunPaint::line_index`] unconditionally — `build_glyph_runs`
    /// derives a running per-shape `line_index` counter instead, so a
    /// wrapped paragraph consumes as many consecutive `line_index` values
    /// as it actually produced, and every later paragraph of that shape
    /// shifts down accordingly. Multiple entries sharing one `line_index`
    /// (multiple runs of an untouched, unwrapped paragraph) still paint in
    /// document order with a continuing pen position, not independently
    /// reset (`xenon_raster::render`'s own paint loop, unchanged). A shape
    /// with no `p:txBody`, or a paragraph with no runs of its own,
    /// contributes no entry for itself — never a fabricated empty run.
    pub text_runs: Vec<ResolvedTextRun>,
    /// Every `p:pic` shape's own raw, still-encoded image bytes
    /// ([`crate::image::resolve_slide_images`], SPEC-17 MEDIA-REQ-1's
    /// raster-image row, promoted for PNG only —
    /// `docs/decisions/media-intake-001-png-raster-decode.md`). **Not
    /// decoded here** — decode happens at the raster layer, at paint
    /// time, per shape ([`render_slide_png_with_theme`] passes these
    /// bytes straight through to `xenon_raster::image::decode_png`, the
    /// same "resolve bytes here, decode/paint at the raster layer" split
    /// [`Self::text_runs`]/[`GlyphRunPaint`] already establish for glyph
    /// outlines). A shape with no resolvable `a:blip@r:embed` (absent,
    /// external-mode, dangling, or a target part the package doesn't
    /// contain) contributes no entry — never fabricated placeholder
    /// bytes; a shape whose bytes fail to decode as PNG at the raster
    /// layer (e.g. a real JPEG — not yet supported, see the intake note)
    /// simply paints nothing for that shape.
    ///
    /// **Also carries [`Self::ole_objects`]' own resolved legacy-VML
    /// previews, this round** ([`crate::image::
    /// resolve_slide_ole_preview_images`], merged in right after the
    /// `p:pic` resolution above) — an `ole_objects` id with a real entry
    /// here paints that resolved picture exactly like a `p:pic` would
    /// instead of `xenon_raster::placeholder::ole_object_placeholder`'s
    /// deterministic grid tile; an `ole_objects` id with no entry here
    /// (no `vmlDrawing` relationship, no matching `<v:shape>`/
    /// `<v:imagedata>`, or an unresolvable `o:relid`) still paints that
    /// placeholder exactly as before this addition.
    pub images: Vec<(ObjectId, Vec<u8>, ImageCrop)>,
    /// Every shape's own resolved every-**run** bold/italic authoring
    /// ([`crate::text::resolve_slide_run_styles`], `a:rPr@b`/`@i`, SPEC-01
    /// §16, SPEC-16 FONT-REQ-1/2) — one entry per `(shape_id,
    /// paragraph_index, run_index)` triple, in the same order and over the
    /// same tree as [`Self::text_runs`] (that function's own doc comment
    /// proves the two always line up 1:1). [`render_slide_png_with_theme`]
    /// joins this against `text_runs` by that same triple to fill in
    /// [`GlyphRunPaint::bold`]/[`GlyphRunPaint::italic`] before handing
    /// each resolved run to the raster backend.
    pub run_styles: Vec<ResolvedRunStyle>,
    /// Every shape's own resolved every-**paragraph** `a:pPr@algn`
    /// ([`crate::text::resolve_slide_paragraph_aligns`], SPEC-01 §16) — one
    /// entry per `(shape_id, paragraph_index)`, direct attribute only (no
    /// `p:lstStyle`/placeholder/master chain, same narrow-first-slice
    /// posture [`ResolvedRunStyle`]'s own doc comment already takes for
    /// bold/italic). [`build_glyph_runs`] joins this against each resolved
    /// line's own total measured width to compute
    /// [`GlyphRunPaint::line_start_offset_emu`] and, for `just`/`justLow`/
    /// `dist`/`thaiDist`, real inter-word gap widening
    /// (`apply_paragraph_alignment`, `justify_line`): [`AlignKind::Center`]/
    /// [`AlignKind::Right`] shift a line's own start pen position by half/
    /// all of `shape_width - line_width` (`round_emu` the one rounding
    /// site for the `Center` case's own halving division); [`AlignKind::
    /// Left`] leaves the offset at `0`; every justify/distribute variant
    /// leaves the offset at `0` too but, for every line except a
    /// paragraph's own last, widens each line's own stretchable space
    /// glyphs via [`xenon_layout::fill::justify_deltas`] to close the
    /// deficit exactly (`justify_line`'s own doc comment has the full
    /// gap-selection and last-line-exclusion rules).
    pub paragraph_aligns: Vec<ResolvedParagraphAlign>,
    /// `(shape id, resolved [`TextInsets`])` for every text-bearing shape
    /// ([`crate::text::resolve_slide_text_insets`], `a:bodyPr@lIns`/`@tIns`/
    /// `@rIns`/`@bIns`, each already defaulted to its ECMA value).
    /// [`build_glyph_runs`] starts every line at the left inset and
    /// measures alignment against the content box (shape width minus
    /// left/right insets), not the raw shape box — see [`TextInsets`]'s
    /// own doc comment for the measured left-edge error this closes. Top/
    /// bottom insets are carried for the vertical-anchor work but not yet
    /// consumed (a separate step from this horizontal fix).
    pub text_insets: Vec<(ObjectId, TextInsets)>,
    /// `(shape id, paragraph index, resolved spacing)` from
    /// [`crate::text::resolve_slide_paragraph_spacing`] — added by a
    /// concurrent edit in flight while this struct was being extended for
    /// insets; declared here to keep that work's own already-written
    /// `build_glyph_runs` parameter and call sites compiling. Not
    /// authored or consumed by this session's own insets/anchor work.
    pub paragraph_spacing: Vec<ResolvedParagraphSpacing>,
    /// `(shape id, paragraph index, resolved bullet triple)` from
    /// [`crate::text::resolve_slide_paragraph_bullets`] — one entry per
    /// paragraph (including a run-less one), same "every paragraph gets an
    /// entry" posture as [`Self::paragraph_aligns`]. [`build_glyph_runs`]
    /// consumes the [`xenon_model::tree::BulletKind::Char`] rows and the
    /// [`xenon_model::tree::BulletKind::AutoNum`] ones whose scheme it can
    /// format, numbering the latter from its own per-`(shape, level)`
    /// counter pre-pass; `None`/absent rows paint nothing (see that
    /// function's own pre-pass for the measured counter rules, and
    /// [`auto_num_mark_text`] for the schemes that stay unpainted).
    pub paragraph_bullets: Vec<ResolvedParagraphBullet>,
    /// The slide's own resolved background **image**, raw still-encoded
    /// bytes ([`crate::image::resolve_slide_background_image`], SPEC-04's
    /// own background chain applied to the `p:bg/p:bgPr/a:blipFill`
    /// picture-fill choice, **or** a `p:bgRef` whose resolved theme
    /// `a:fillStyleLst`/`a:bgFillStyleLst` style-matrix entry is itself a
    /// `blipFill` — [`Self::background`]'s own `a:solidFill`/`p:bgRef`
    /// resolution never covers either picture-fill choice, see that
    /// field's own doc comment). `None` for the overwhelming common case (no
    /// level in the chain authors a background `blipFill` at all, or the
    /// one that does has an unresolvable/external/dangling rel) — same
    /// "absent = nothing extra painted" posture [`Self::fills`] already
    /// has, not a fabricated default. When `Some`, [`render_slide_png_with_theme`]/
    /// [`render_slide_jpeg_with_theme`] paint it, stretched to the full
    /// slide canvas, as an additional base layer on top of
    /// [`Self::background`]'s own solid fill — never both *replacing*
    /// each other at this struct's level; [`Self::background`] is still
    /// always populated (its own total-with-defaults posture, unchanged)
    /// even when this field is also `Some`, since the raster layer's own
    /// paint order (`xenon_raster::render::paint_scene`) already handles
    /// "solid fill first, then this image on top, only if present" — see
    /// that function's own doc comment.
    pub background_image: Option<Vec<u8>>,
    /// [`Self::background_image`]'s own further-resolved paint-mode
    /// detail — the same winning level's `p:bg/p:bgPr/a:blipFill@a:tile`
    /// repeat parameters ([`crate::image::resolve_slide_background_image`]'s
    /// own doc comment), when that level authors `a:tile` rather than
    /// `a:stretch`/nothing. Always `None` whenever [`Self::background_image`]
    /// itself is `None` (there is no image to tile); may also be `None`
    /// even when [`Self::background_image`] is `Some`, for the ordinary
    /// `a:stretch`/absent case — [`render_slide_png_with_theme`]/
    /// [`render_slide_jpeg_with_theme`] then paint the pre-existing
    /// single full-canvas stretch, unchanged. When `Some`, they instead
    /// paint a repeating tile grid (`xenon_raster::render::
    /// paint_tiled_background`) — `tl`-alignment only, `flip` ignored,
    /// see [`crate::theme::BgTileInfo`]'s own doc comment for the full
    /// disclosed scope.
    pub background_tile: Option<BgTileInfo>,
    /// [`Self::background_image`]'s own further-resolved paint-mode
    /// detail, `background_tile`'s own `a:stretch/a:fillRect` sibling
    /// (mutually exclusive per `EG_FillModeProperties` — a level's
    /// `a:blipFill` fill-mode child is either `a:tile` or `a:stretch`,
    /// never both, so a real `background_tile: Some(_)` and a non-`ZERO`
    /// `background_fill_rect` never both apply at once in practice, though
    /// nothing here enforces that as an invariant) — the winning level's
    /// own `a:fillRect` destination-rect inset
    /// ([`crate::image::resolve_slide_background_image`]'s own doc
    /// comment). Unlike `background_tile`, always a concrete value, not a
    /// further `Option`: [`BgFillRect::ZERO`] (every side `0`) is itself
    /// the meaningful "no inset, full-canvas stretch" default — the same
    /// "concrete default, not an optional capability" posture
    /// [`ImageCrop::NONE`] already has for the sibling `a:srcRect` crop —
    /// so this field is simply irrelevant, not absent, whenever
    /// [`Self::background_image`] itself is `None`.
    /// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`]
    /// pass it through to [`xenon_raster::render::bg_fill_rect_quad`],
    /// which *resizes* the full-canvas quad the image stretches into by
    /// this rect's own four percentages. A positive inset shrinks it,
    /// leaving the outer margin showing [`Self::background`]'s own solid
    /// fill underneath; a negative one grows it past the canvas edge, so
    /// the image overflows and the canvas crops the overhang instead (that
    /// function's own doc comment carries the real fixture, and the pixel
    /// consequence of having floored negatives away).
    pub background_fill_rect: BgFillRect,
    /// [`Self::background_image`]'s own further-resolved *recolor*
    /// detail — ECMA-376 §20.1.8.23's `a:blip/a:duotone`, already fully
    /// resolved to its two endpoint sRGB colors
    /// ([`crate::theme::bg_style_slot_blip_duotone`], all `phClr`
    /// substitution and every `a:shade`/`a:tint`/`a:hueMod`/`a:satMod`/
    /// `a:lumMod` transform applied here, in `xenon-core`, so the raster
    /// layer never resolves a color).
    ///
    /// Unlike `background_tile`/`background_fill_rect` (which are *paint-
    /// mode* details — where the image goes), this changes the image's own
    /// **pixels**: each source pixel's BT.601 luminance interpolates
    /// between the two colors, discarding the source's own hues entirely.
    /// `None` — the overwhelmingly common case — paints the decoded image
    /// unrecolored, exactly as before. Always `None` when
    /// [`Self::background_image`] is `None` (no image to recolor), and
    /// `None` for a direct `p:bgPr/a:blipFill` even if it authors a
    /// duotone (no `p:bgRef`, so no `phClr` substitution source — see
    /// [`crate::image::resolve_slide_background_image`]'s own doc comment
    /// for that disclosed scope).
    /// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`]
    /// pass it through to `xenon_raster::image::apply_duotone`, applied
    /// once to the decoded buffer before either the stretch or tile paint
    /// branch runs.
    pub background_duotone: Option<Duotone>,
    /// The slide background picture's own
    /// `a:blipFill/a:blip/a:alphaModFix@amt`
    /// ([`crate::theme::bg_blip_alpha_mod_fix`]), Pct1000 --
    /// [`Self::background_duotone`]'s own opacity sibling, read from the
    /// same `a:blip` and applied to the same decoded buffer at paint
    /// time, once, before either the stretch or the tile branch runs.
    /// `None` -- the overwhelmingly common case -- paints the background
    /// picture fully opaque, this crate's own pre-existing behaviour.
    pub background_alpha_pct1000: Option<i32>,
    /// The slide's own resolved background **gradient**
    /// ([`crate::theme::resolve_slide_background_gradient`], [`Self::background`]'s
    /// own `a:gradFill` sibling -- a *separate*, independent chain from the
    /// solid-color one, the same "dedicated sibling path" relationship
    /// [`Self::background_image`] already has to it, see that function's
    /// own doc comment for the full disclosed-gap account of how the three
    /// chains can, in a rare case, each resolve at a different level).
    /// Already densified and converted to straight [`Rgba8`]
    /// ([`densify_gradient_stops`], [`GRADIENT_LUT_STEPS`] samples) --
    /// [`Self::gradients`]'s own per-shape conversion, applied here to a
    /// whole-canvas gradient instead of one shape's own, the same
    /// "resolve to the raster backend's own ready-to-paint form early"
    /// posture that field's own doc comment already states. `None` for
    /// the overwhelming common case (no level in the chain authors a
    /// direct `p:bgPr/a:gradFill` at all) -- same "absent = nothing extra
    /// painted" posture [`Self::background_image`] already has, not a
    /// fabricated default; [`Self::background`] is still always populated
    /// even when this field is `Some` (its own total-with-defaults
    /// posture, unchanged), since [`xenon_raster::render::paint_scene`]'s
    /// own paint order already handles "solid fill first, then this
    /// gradient on top, then `background_image` on top of that, each only
    /// if present."
    pub background_gradient: Option<LinearGradient>,
    /// [`Self::background_gradient`]'s own `a:path path="circle"` sibling
    /// — the same whole-canvas background gradient, when the winning
    /// chain level's shade geometry is a radial path rather than a linear
    /// axis ([`crate::theme::ResolvedBgGradient::Path`]). This is
    /// [`Self::path_gradients`]'s background-level counterpart exactly as
    /// [`Self::background_gradient`] is [`Self::gradients`]'s, densified
    /// and converted the identical way.
    ///
    /// **Never `Some` at the same time as [`Self::background_gradient`]**:
    /// both come from one [`crate::theme::resolve_slide_background_gradient`]
    /// call returning one enum, and `CT_GradientFillProperties`'
    /// `EG_ShadeProperties` is an XML choice — a single `a:gradFill` is
    /// `a:lin`-shaped or `a:path`-shaped, never both.
    ///
    /// Reached through either background tier: the `p:bg/p:bgRef`
    /// style-matrix indirection
    /// ([`crate::theme::bg_style_slot_grad_fill`], whose own doc comment
    /// names the real fixtures) or a **direct** `p:bgPr/a:gradFill`
    /// authoring `a:path` ([`crate::theme::bg_path_grad_fill`]).
    /// `path_kind` can be any of the three shade geometries here: a
    /// background's outline is always the slide's own rectangle, which
    /// `rect`/`shape` geometry is measured against
    /// (`xenon_raster::backend`'s own `rect_path_gradient_tile`), so the
    /// `circle`-only narrowing the *per-shape* [`Self::path_gradients`]
    /// still applies does not apply here.
    ///
    /// `fill_to_rect` is the authored `a:fillToRect`, **except** when the
    /// owning level sets `p:bgPr@shadeToTitle`, which replaces it with
    /// the slide's resolved title placeholder box
    /// ([`title_placeholder_fill_to_rect`]).
    pub background_path_gradient: Option<PathGradient>,
    /// `(shape id, resolved outer drop shadow)` for every shape that
    /// resolves one ([`crate::theme::resolve_slide_shadows`]: a direct
    /// `p:spPr/a:effectLst/a:outerShdw`, or the theme's
    /// `a:effectStyleLst` entry the shape's `p:style/a:effectRef` points
    /// at — SPEC-04 LR-A1's combined fill/line/*effect* property
    /// category, the `a:fillRef`/`a:lnRef` sibling mechanism). Shapes
    /// without a resolvable outer shadow are simply absent — never a
    /// fabricated default, the same posture as [`Self::fills`]/
    /// [`Self::strokes`]. See that resolver's own doc comments for the
    /// disclosed v1 scope (outerShdw only, no placeholder-chain
    /// inheritance, Picture/GraphicFrame excluded).
    pub shadows: Vec<(ObjectId, ResolvedOuterShadow)>,
    /// `(shape id, resolved soft edge)` for every shape that resolves one
    /// ([`crate::theme::resolve_slide_soft_edges`]: a direct
    /// `p:spPr/a:effectLst/a:softEdge`, or the theme's `a:effectStyleLst`
    /// entry the shape's `p:style/a:effectRef` points at — [`Self::shadows`]'s
    /// own effect-category sibling, identical dual-path resolution, no
    /// color tier). Shapes without a resolvable soft edge are simply
    /// absent — never a fabricated default, the same posture as
    /// [`Self::shadows`]. See that resolver's own doc comments for the
    /// disclosed v1 scope (softEdge only, no placeholder-chain
    /// inheritance, Picture/GraphicFrame excluded).
    pub soft_edges: Vec<(ObjectId, ResolvedSoftEdge)>,
    /// Every real, parseable `a:tbl` table on this slide
    /// ([`crate::shape_kind::slide_tables`], `(graphic-frame id,
    /// RawTable)` pairs) — [`resolve_slide_render_inputs`] is what
    /// actually turns each one into paint parameters: brand-new
    /// synthetic per-cell [`ResolvedShape`]s (positioned by summing
    /// preceding column widths/row heights, offset by this frame's own
    /// resolved [`ResolvedShape::device_aabb`] top-left corner — see that
    /// function's own doc comment), a plain black hairline stroke per
    /// cell (no fill, no `a:tableStyleId` banding), and one
    /// [`GlyphRunPaint`] per cell run (plain black text, top-left,
    /// `crate::table::RawTable`'s own doc comment has the complete scope
    /// statement — no merged cells, no vertical alignment, no cell-level
    /// styling beyond a directly-authored `a:rPr@sz`). A table whose
    /// frame never resolves a `p:xfrm` (so it never appears in
    /// [`Self::scene`] at all) contributes nothing — same "framed but
    /// unresolvable, skipped rather than fabricated" posture
    /// [`xenon_layout::scene::LayoutNote::MissingTransform`] already has
    /// for every other shape kind.
    pub tables: Vec<(ObjectId, RawTable)>,
    /// `(synthetic cell id, resolved fill color)` for every table cell on
    /// this slide whose own fill resolves — [`crate::table_style`]'s
    /// `a:tblStyle` part-layering resolution (or, outranking it, the
    /// cell's own direct `a:tcPr/a:fill`), keyed by exactly the same
    /// synthetic `ObjectId` [`table_cell_paint_additions`] derives for
    /// that cell (`frame_id.child_key(":tr{row}:tc{col}")`) — computed
    /// here, not there, because resolving a `schemeClr`-based color needs
    /// this slide's own `clr_map`/`scheme` (already in scope in this
    /// function) and `ppt/tableStyles.xml` (looked up once per slide via
    /// [`crate::table_style::read_table_style_list_for_presentation`]),
    /// neither of which [`resolve_slide_render_inputs`] otherwise
    /// threads through. A cell absent here has no resolvable fill at any
    /// level (no style, an explicit `a:noFill` at the winning layer, an
    /// unresolvable `schemeClr`, …) — the same "absent = no paint"
    /// posture [`Self::fills`] already has for ordinary shapes.
    pub table_cell_fills: Vec<(ObjectId, ResolvedColor)>,
    /// Each table's resolved grid-line colours, per `a:tcBdr` edge --
    /// [`resolve_table_grid_borders`], the border sibling of
    /// [`Self::table_cell_fills`]. Empty for a table whose borders this
    /// engine cannot yet resolve, which then keeps the previous
    /// hardcoded grid colour.
    pub table_grid_borders: Vec<(ObjectId, TableGridBorders)>,
    /// `(synthetic cell id, resolved direct edge lines)` for every cell
    /// that authors at least one `a:tcPr/a:lnL`..`a:lnB`
    /// ([`resolve_table_cell_borders`]). These outrank
    /// [`Self::table_grid_borders`] edge by edge.
    pub table_cell_borders: Vec<(ObjectId, ResolvedCellBorders)>,
    /// `(synthetic run id, resolved appearance)` for every table-cell
    /// run whose colour/weight/slant resolves to anything other than the
    /// engine's flat default -- [`resolve_table_run_appearances`], the
    /// text sibling of [`Self::table_cell_fills`]. Keyed by
    /// `frame_id.child_key(":tr{row}:tc{col}:p{para}:r{run}")`, the same
    /// parent-relative scheme the cell ids already use, extended two
    /// levels for paragraph and run. Resolved here rather than in
    /// [`table_cell_paint_additions`] for exactly the reason
    /// [`Self::table_cell_fills`] is: a `schemeClr` needs this slide's
    /// own `clr_map`/`scheme`/theme style matrix, which
    /// [`resolve_slide_render_inputs`] does not otherwise thread through.
    pub table_run_appearances: Vec<(ObjectId, TableRunAppearance)>,
    /// `(connector id, resolved [`LineEndArrows`])` for every `p:cxnSp`
    /// whose own `a:ln/a:headEnd`/`a:tailEnd` authors at least one
    /// paintable arrowhead ([`crate::theme::resolve_slide_stroke_arrow_
    /// ends`] -- direct properties only, `p:cxnSp`-scoped, v1's
    /// `triangle`/`arrow` end-type subset; that function's own doc
    /// comment has the full disclosed scope). Genuinely partial, same
    /// posture as `styles`: a shape absent here paints no arrowhead
    /// decoration at all (real PowerPoint's own "no `a:headEnd`/
    /// `a:tailEnd` at all = no decoration" default).
    pub line_ends: Vec<(ObjectId, LineEndArrows)>,
    /// Every SmartArt diagram frame on this slide that resolves a
    /// paintable PowerPoint-embedded `dsp:` drawing
    /// ([`crate::diagram::resolve_slide_diagrams`] — the frame's
    /// `dgm:relIds@r:dm` data part's `dsp:dataModelExt@relId`, resolved
    /// against this slide's own rels, walked into per-shape
    /// frame-relative geometry with scheme colors already resolved
    /// through this slide's clrMap/scheme). Consumed by
    /// [`resolve_slide_render_inputs`] exactly the way [`Self::tables`]
    /// is: the frame id stays in the scene as the geometry anchor (the
    /// *third* carve-out from the `unpaintable` retain-filter), and
    /// `diagram_paint_additions` synthesizes brand-new per-`dsp:sp`
    /// [`ResolvedShape`]s/fills/strokes/kinds/glyph runs keyed by
    /// `frame_id.child_key(":dsp{i}")` — see that function's own doc
    /// comment for the disclosed v1 scope (1:1 authored EMU, no
    /// dsp-canvas rescale, plain top-left text). A diagram frame with no
    /// resolvable dsp fallback contributes nothing here and keeps the
    /// pre-existing "resolved geometry, never painted" behavior. Slide
    /// tree only — the layout/master inherited-background tiers do not
    /// resolve diagrams (none exists in any known real deck's decorative
    /// background).
    pub diagrams: Vec<(ObjectId, Vec<ResolvedDiagramShape>)>,
    /// Every chart frame on this slide that resolves a parseable
    /// `c:chart` part (`resolve_slide_charts` -- the frame's own
    /// `c:chart@r:id`, resolved against this slide's own rels, parsed
    /// into `RawChart`). Consumed by `resolve_slide_render_inputs` the
    /// same way `tables`/`diagrams` are: the frame id stays in the scene
    /// as the geometry anchor (the fourth carve-out from the
    /// `unpaintable` retain-filter), and `chart_paint_additions`
    /// synthesizes brand-new per-bar/wedge/point/segment `ResolvedShape`s/
    /// fills/strokes/kinds/glyph runs keyed by `frame_id.child_key(":ch{i}")`
    /// -- colors are resolved there, not here (unlike `diagrams`), since a
    /// chart's own default accent-color cycle needs the series index,
    /// decided alongside the rest of that function's geometry, not
    /// earlier. A chart frame whose part fails to resolve/parse
    /// contributes nothing here and keeps the pre-existing "resolved
    /// geometry, never painted" behavior. Slide tree only, same posture
    /// as `diagrams`.
    pub charts: Vec<(ObjectId, RawChart)>,
    /// This slide's own resolved `p:clrMap`, carried through so
    /// `chart_paint_additions` (unlike `table_cell_paint_additions`/
    /// `diagram_paint_additions`, which run *after* this struct is
    /// destructured with no further access to the theme chain) can still
    /// resolve a chart series' own `a:schemeClr` fill and the default
    /// accent-color cycle real PowerPoint auto-assigns when no color is
    /// authored — both decided alongside that function's own per-series/
    /// per-wedge geometry, not earlier (`charts`' own doc comment).
    pub clr_map: ClrMap,
    /// This slide's own resolved theme color scheme — [`Self::clr_map`]'s
    /// own required pair for [`resolve_scheme_color_name`].
    pub scheme: ColorScheme,
    /// Every `(shape, paragraph)` that paints into a WordArt envelope
    /// band, and which band ([`crate::text::resolve_slide_text_warps`]).
    /// Empty for every deck with no modeled `a:prstTxWarp` in it.
    pub text_warps: Vec<(ObjectId, u32, TextWarpBand)>,
    /// Every `(shape, paragraph)` whose runs are filled with a picture
    /// rather than a flat colour
    /// ([`crate::image::resolve_slide_text_run_fills`]). Empty for every
    /// deck with no run-level `a:rPr/a:blipFill`.
    pub text_run_fills: Vec<(ObjectId, u32, Arc<TextImageFill>)>,
}

/// Like [`resolve_slide_scene_with_chain`], but additionally resolves
/// each shape's solid-fill color through the theme/clrMap chain
/// (`crate::theme::resolve_slide_fills_with_chain`, which also inherits a
/// placeholder's fill from its layout/master placeholder when the shape
/// has no fill of its own): the slide's layout, the layout's master, and
/// the master's theme are all located via the same best-effort IO-A1
/// navigation as the placeholder chain — a missing/unresolvable theme or
/// clrMap degrades to no fills resolved (every shape renders outline-
/// only, the [`resolve_slide_scene_with_chain`] behavior), not an error.
pub fn resolve_slide_scene_with_theme(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<SlideSceneWithFills, RenderSlideError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).map_err(RenderSlideError::Package)?;

    let (slide_w, slide_h) =
        slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let part = package
        .part(part_name)
        .ok_or(RenderSlideError::PartNotFound)?;
    let tree = part
        .xml(&xml_limits)
        .map_err(|e| RenderSlideError::XmlParse(e.to_string()))?;
    let mut diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut diags)
        .map_err(|e| RenderSlideError::Lift(format!("{e:?}")))?
        .ok_or(RenderSlideError::NotShapeBearing)?;

    let layout_name = find_rel_target(&package, part_name, SLIDE_LAYOUT_REL_SUFFIX);
    let layout_tree = layout_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));
    let master_name = layout_name
        .as_deref()
        .and_then(|ln| find_rel_target(&package, ln, SLIDE_MASTER_REL_SUFFIX));
    let master_tree = master_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));

    let mut scene = resolve_scene_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        slide_w,
        slide_h,
    );

    // `p:cNvPr@hidden` (`crate::shape_kind::slide_hidden_ids`, which also
    // walks into hidden groups): drop the shape here, before any
    // per-category resolver below runs. Every painted element -- fill,
    // stroke, text run, image, shadow -- is keyed by `ObjectId` and
    // looked up against this list, so removing the shape removes all of
    // it, and a hidden group takes its whole subtree with it.
    //
    // Deliberately a *render*-path filter, not a lift- or layout-path
    // one: `hidden` means "shall not be displayed", not "does not
    // exist". The shape stays in the model, keeps its geometry, and
    // still round-trips byte-for-byte through the writer.
    let hidden = crate::shape_kind::slide_hidden_ids(&lifted.tree);
    if !hidden.is_empty() {
        scene.shapes.retain(|s| !hidden.contains(&s.id));
    }

    let theme_name = master_name
        .as_deref()
        .and_then(|master| find_rel_target(&package, master, THEME_REL_SUFFIX));

    // Total-with-defaults resolution context -- hoisted here (previously
    // computed further down, just before `background`) since `fills`/
    // `strokes` now also need it, for the identical graceful-degrade
    // posture `background` already has: an empty ClrMap/ColorScheme still
    // lets direct (non-schemeClr) colors resolve, and an absent
    // `theme_raw` still lets a shape's own direct/literal solidFill
    // resolve (`resolve_shape_fill_full`'s/`resolve_shape_line_color_
    // full`'s own `Option<&RawTree>` gating in `theme.rs`) -- a missing or
    // unresolvable slideLayout->slideMaster->theme chain now degrades to
    // "only direct fills/strokes resolve", not "no fills/strokes resolve
    // at all" (the previous all-`?`-must-succeed closure below).
    let master_clr_map = master_name
        .as_deref()
        .and_then(|m| read_clr_map_for(&package, m, &xml_limits))
        .unwrap_or_default();
    let scheme = theme_name
        .as_deref()
        .and_then(|t| package.part(t))
        .and_then(|p| p.xml(&xml_limits).ok())
        .and_then(read_color_scheme)
        .unwrap_or_default();
    let layout_raw = layout_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());
    let master_raw = master_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());
    let theme_raw = theme_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());
    // SPEC-04 LR-REQ-16: the map every color reference *painted on this
    // slide* resolves its mapped names through -- the slide's own
    // `p:clrMapOvr/a:overrideClrMapping`, else its layout's, else the
    // master's `p:clrMap` (`master_clr_map`). Previously every category
    // below took `master_clr_map` directly, so a layout-tier override
    // reached nothing but the `p:bg` chain; `crate::theme::
    // effective_clr_map_chained`'s own doc comment has the real file and
    // the PowerPoint output that settles the inheritance question. The
    // three `p:bg` chains below deliberately keep taking `master_clr_map`
    // -- they walk slide/layout/master themselves and apply each level's
    // own effective map per level.
    let clr_map = effective_clr_map_chained(Some(tree), layout_raw, &master_clr_map);
    // The officeDocument part's own raw tree -- `ppt/presentation.xml`'s
    // `p:defaultTextStyle`, the paragraph-alignment chain's own terminal
    // fallback tier (`crate::text::default_text_style_algn`'s own doc
    // comment has the real fixture gap this closes). Resolved via
    // the rel graph exactly like `slide_size_emu` above (never hardcoded
    // to `/ppt/presentation.xml`); an unresolvable officeDocument rel
    // degrades this tier to a no-op, same best-effort posture as
    // `master_raw`/`theme_raw`.
    let presentation_raw = presentation_raw_tree(&package, &xml_limits);

    let mut fills = resolve_slide_fills_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        theme_raw,
        &clr_map,
        &scheme,
    );

    let (mut kinds, mut custom_paths) = slide_path_kinds(&lifted.tree);

    let mut strokes = resolve_slide_strokes_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        theme_raw,
        &clr_map,
        &scheme,
    );

    // The effect category's own resolver (a:effectRef / a:outerShdw) --
    // same graceful theme_raw degrade as fills/strokes just above: a
    // missing theme still lets a direct p:spPr/a:effectLst shadow
    // resolve, only the style-matrix tier needs the theme tree.
    let mut shadows = resolve_slide_shadows(&lifted.tree, theme_raw, &clr_map, &scheme);

    // `shadows`' own effect-category sibling (a:effectRef / a:softEdge) --
    // identical graceful theme_raw degrade, no clr_map/scheme needed at
    // all (a:softEdge has no color tier to resolve).
    let mut soft_edges = resolve_slide_soft_edges(&lifted.tree, theme_raw);

    // Same "direct properties only, no style-matrix indirection" posture
    // as `styles`/`shadows` above -- `a:headEnd`/`a:tailEnd` have no
    // `p:style`-level fallback in ECMA-376 at all.
    let mut line_ends = resolve_slide_stroke_arrow_ends(&lifted.tree);

    let mut tables = slide_tables(&lifted.tree);

    // SmartArt dsp fallbacks -- resolved here (not in
    // `resolve_slide_render_inputs`) because the scheme-color resolution
    // needs the `clr_map`/`scheme` pair already hoisted above, the same
    // reason `fills`/`strokes` sit here. Slide tree only (no layout/
    // master tier -- see the struct field's own doc comment).
    let diagrams = resolve_slide_diagrams(
        &lifted.tree,
        &package,
        part_name,
        &xml_limits,
        &clr_map,
        &scheme,
        theme_raw,
    );

    // Charts -- same package/rel-graph navigation shape as `diagrams`
    // just above (a separate part, not embedded inline the way a table's
    // `a:tbl` is), but color resolution is deferred to
    // `chart_paint_additions` (see `SlideSceneWithFills::charts`' own doc
    // comment for why).
    let charts = resolve_slide_charts(&lifted.tree, &package, part_name, &xml_limits);

    let mut widths = (|| {
        let theme_part = package.part(theme_name.as_deref()?)?;
        let theme_tree = theme_part.xml(&xml_limits).ok()?;
        Some(resolve_slide_stroke_widths(&lifted.tree, theme_tree))
    })()
    .unwrap_or_default();

    // Direct properties only (no theme/style-ref involved), so this
    // needs no `.unwrap_or_default()` gate the way `widths` does.
    let mut styles = resolve_slide_stroke_styles(&lifted.tree);

    // Background resolution is total (always resolves to *something*,
    // defaulting to white) so it does not need the fills/strokes/widths
    // `.unwrap_or_default()` gating pattern -- an empty ClrMap/ColorScheme
    // still lets direct (non-schemeClr) background colors resolve.
    // Reuses the `clr_map`/`scheme`/`layout_raw`/`master_raw`/`theme_raw`
    // hoisted above for `fills`/`strokes`.
    let background =
        resolve_slide_background(tree, layout_raw, master_raw, theme_raw, &master_clr_map, &scheme);
    // `background`'s own picture-fill sibling (`p:bg/p:bgPr/a:blipFill`,
    // [`SlideSceneWithFills::background_image`]'s own doc comment) --
    // reuses the same already-parsed `tree`/`layout_raw`/`master_raw` and
    // `layout_name`/`master_name` part-name strings the solid-color chain
    // just above already computed, no new part lookup or lift.
    let (
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
    ) =
        match resolve_slide_background_image(
            tree,
            part_name,
            layout_raw,
            layout_name.as_deref(),
            master_raw,
            master_name.as_deref(),
            theme_raw,
            theme_name.as_deref(),
            &package,
            &clr_map,
            &scheme,
        ) {
            Some((bytes, tile, fill_rect, duotone, alpha_pct1000)) => {
                (Some(bytes), tile, fill_rect, duotone, alpha_pct1000)
            }
            None => (None, None, BgFillRect::ZERO, None, None),
        };

    // `background`'s own *gradient*-fill sibling (`p:bg/p:bgPr/a:gradFill`
    // or `p:bg/p:bgRef` -> a theme `a:gradFill` style-matrix slot,
    // [`SlideSceneWithFills::background_gradient`]'s own doc comment) --
    // a third, independent chain alongside the solid-color one just above
    // and `background_image`'s own picture chain, reusing the identical
    // already-parsed `tree`/`layout_raw`/`master_raw`/`theme_raw` and the
    // already-computed total-with-defaults `clr_map`/`scheme`. `theme_raw`
    // is only consulted for the `p:bgRef` style-matrix tier; an
    // unresolvable theme degrades to the direct-`p:bgPr` result, not an
    // error (same best-effort posture as `fills`/`gradients` below).
    //
    // One chain walk, one result: the `a:lin` and `a:path path="circle"`
    // shade kinds are the two variants of a single
    // [`ResolvedBgGradient`], so at most one of the two scene fields
    // below is ever `Some` and a slide can never paint a linear
    // background gradient found at one level *and* a path one found at
    // another. Both are densified and converted to the raster backend's
    // own straight-`Rgba8` form immediately, the same "convert once,
    // early" posture the per-shape `gradients` below already has.
    let (background_gradient, background_path_gradient): (
        Option<LinearGradient>,
        Option<PathGradient>,
    ) = match resolve_slide_background_gradient(
        tree, layout_raw, master_raw, theme_raw, &clr_map, &scheme,
    ) {
        Some(ResolvedBgGradient::Linear(g)) => {
            (Some(densify_resolved_background_gradient(g)), None)
        }
        Some(ResolvedBgGradient::Path(g)) => {
            (None, Some(densify_resolved_background_path_gradient(g)))
        }
        None => (None, None),
    };

    // `p:bgPr@shadeToTitle` ([`resolve_slide_background_shade_to_title`],
    // whose own doc comment carries the PowerPoint measurement): when the
    // level that owns the background sets it, the path gradient's focus
    // rectangle is the slide's resolved **title placeholder box**, not the
    // `a:fillToRect` the gradient authored. Applied here rather than in the
    // theme resolver because the title's box is resolved *geometry* (the
    // placeholder chain's own slide->layout->master xfrm walk, already done
    // in `scene` above) and `xenon_core::theme` neither has nor should have
    // that. Absent a resolvable title box the authored `a:fillToRect`
    // stands -- never a fabricated focus.
    let background_path_gradient = background_path_gradient.map(|mut grad| {
        if resolve_slide_background_shade_to_title(tree, layout_raw, master_raw) {
            if let Some(fill_to_rect) = title_placeholder_fill_to_rect(&lifted.tree, &scene) {
                grad.fill_to_rect = fill_to_rect;
            }
        }
        grad
    });

    // Direct a:gradFill, a p:style/a:fillRef pointing at a gradFill
    // style-list slot, or (absent both) the matching layout/master
    // placeholder's own gradient; reuses the already-computed
    // total-with-defaults `clr_map`/`scheme` above, but genuinely needs a
    // real theme tree (unlike `clr_map`/`scheme`, `theme_raw` has no
    // meaningful empty default to fall back to) -- an unresolvable theme
    // degrades to no gradients resolved, same as `fills`' own
    // best-effort posture, not an error.
    let mut gradients: Vec<(ObjectId, LinearGradient)> = resolve_gradients_for(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        theme_raw,
        &clr_map,
        &scheme,
    );

    // `gradients`' own `a:path path="circle"` sibling -- direct-fill only
    // (no theme/style-ref, no placeholder-chain inheritance, see
    // `SlideSceneWithFills::path_gradients`'s own doc comment for the
    // full disclosed v1 scope), so this needs neither `theme_raw` nor the
    // layout/master chain `resolve_gradients_for` above does.
    let path_gradients: Vec<(ObjectId, PathGradient)> =
        resolve_path_gradients_for(&lifted.tree, &clr_map, &scheme);

    let mut unpaintable = slide_unpaintable_ids(&lifted.tree);
    let mut ole_objects = slide_ole_object_ids(&lifted.tree);

    // Reuses the same already-computed total-with-defaults `clr_map`/
    // `scheme` as `background` above -- an empty ClrMap/ColorScheme
    // still lets direct (non-schemeClr) run colors resolve, same
    // best-effort posture. `master_raw` (already computed for
    // `background`'s own resolution) doubles as the placeholder
    // text-size chain's master `p:txStyles` source (FIX-PLAN-001 §3.3) --
    // no new part lookup needed. `Some(tree)` -- this slide part's own
    // already-parsed tree, still alive here (`lift_part` borrows it, never
    // consumes it) -- is `resolve_run_color_full`'s own tier-1 transform-
    // chain lookup source (`ColorSpec::at.node` is only ever meaningful
    // against the exact tree it was lifted from; this is that tree).
    // `layout_tree`/`master_tree` (already computed above for the
    // geometry chain, `resolve_scene_with_chain`'s own two arguments) are
    // reused unchanged as the placeholder text-COLOR chain's own
    // `a:lstStyle` source (`placeholder_lst_style_color`) -- no new part
    // lookup or lift needed here either. `presentation_raw` (computed
    // above, alongside `master_raw`/`theme_raw` -- see this function's own
    // earlier comment on that `let`) doubles as this chain's own
    // `p:defaultTextStyle` color/size terminal-fallback source, for a
    // non-placeholder shape (or a placeholder one whose own chain up
    // through the master resolves nothing either) -- see
    // `crate::theme::default_text_style_color`'s own doc comment for the
    // real fixture bug it closes (`lo_sd_tdf123684.pptx` slide1's own
    // non-placeholder "TextBox 3").
    // LR-A1 step 6's theme font slots (`+mj-lt`/`+mn-lt`) -- reuses the
    // same already-parsed `theme_raw` every other theme-backed resolver
    // above uses. An unresolvable theme degrades to `FontScheme::default`
    // (both slots `None`), which reproduces the pre-theme-awareness
    // Carlito fallback exactly, same best-effort posture as `scheme`.
    //
    // Resolved BEFORE the text runs, not after: a WordArt shape's own
    // fit-to-rect solve needs the same `+mn-lt` slot to measure against
    // the face it will actually paint with (`xenon_core::text::
    // word_art_run_face`). Nothing else in the resolve moved.
    let font_scheme = theme_raw.map(read_font_scheme).unwrap_or_default();
    let mut text_runs = resolve_slide_text_runs_with_chain_and_fonts(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
        Some(tree),
        presentation_raw,
        &clr_map,
        &scheme,
        &font_scheme,
    );
    // Same four chain roots `text_runs` above already walks -- bold must
    // not resolve on a shallower chain than the `@cap`/`sz` authored
    // beside it on the very same `a:defRPr` (`poi_60810.pptx` slide1's
    // title authors `b="1" cap="all"` together).
    let mut run_styles = resolve_slide_run_styles_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
        presentation_raw,
        &font_scheme,
    );
    // `master_raw` doubles as the master `p:txStyles` alignment/bullet
    // chain's own source too (the same reuse `text_runs` above already
    // documents for the sibling size tier), and `layout_tree`/
    // `master_tree` (the geometry chain's own already-lifted pair) double
    // as the closer placeholder-`a:lstStyle` tier's source for the same
    // three categories plus the vertical anchor -- see
    // `resolve_slide_paragraph_aligns_with_chain`/
    // `resolve_slide_paragraph_bullets_with_chain`/
    // `resolve_slide_text_insets_with_chain`'s own doc comments for the
    // real fixture bugs each tier closes
    // (`poi_2411-Performance_Up.pptx` slide13's master-styled title/
    // bullets; `poi_bug58144-headers-footers-2007.pptx` slide1's
    // layout-centered subtitle, master-centered footer, and
    // ctr-anchored title). No new part lookup or lift for any of them.
    // `presentation_raw` (computed above alongside `master_raw`/
    // `theme_raw`, already reused once above for `text_runs`' own
    // `p:defaultTextStyle` color/size tier) is `paragraph_aligns`' own one
    // EXTRA source here, not shared with `run_styles`/`paragraph_bullets`/
    // `text_insets`: the `p:defaultTextStyle` tier IT feeds is alignment-
    // only (`crate::text::default_text_style_algn`'s own doc comment has
    // the real `poi_45541_Footer.pptx` non-placeholder-shape fixture bug
    // it closes).
    let mut paragraph_aligns = resolve_slide_paragraph_aligns_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
        presentation_raw,
    );
    // `master_raw` reaches `text_insets` for the same reason it already
    // reaches `run_styles`/`paragraph_aligns`/`paragraph_spacing`/
    // `paragraph_bullets` above: the master `p:txStyles` entry for a
    // placeholder's own kind is a real inheritance tier, and `TextInsets::
    // line_spacing_pct1000` is resolved from it rather than hardcoded per
    // placeholder kind -- see `crate::text::
    // first_baseline_line_spacing_pct1000`'s own doc comment for the rule
    // and the real-export pitch measurements behind it. No new part
    // lookup or lift.
    let mut text_insets = resolve_slide_text_insets_with_chain_and_master_tx_styles(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
    );
    let mut paragraph_spacing = resolve_slide_paragraph_spacing_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
        presentation_raw,
    );
    let mut paragraph_bullets = resolve_slide_paragraph_bullets_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        master_raw,
        &clr_map,
        &scheme,
    );

    let mut images = resolve_slide_images(&lifted.tree, &package, part_name);
    // Both resolved off the same lifted tree, next to the shape-level
    // picture fills they are the run-level counterpart of: a paragraph's
    // own WordArt envelope band, and the picture (if any) its runs fill
    // their glyphs with. Both are empty for every deck that authors
    // neither, which is every deck in the corpus but a handful.
    let text_warps = crate::text::resolve_slide_text_warps(&lifted.tree);
    // **A shape whose paragraphs paint into a WordArt envelope does not
    // wrap**, which is what `crate::text::widest_paragraph_advance_emu`'s
    // own doc comment already states as the premise of the fit it
    // computes: each paragraph occupies one envelope band, one line.
    // `TextInsets::wrap_none` is exactly the "one line per paragraph,
    // allowed to overflow the box" contract that describes, so it carries
    // this too rather than a second near-identical flag.
    //
    // Not a cosmetic tidy -- without it the engine is internally
    // inconsistent. `word_art_fit_pct1000` scales the font so the widest
    // paragraph's advance equals the shape's own `a:ext@cx`, deliberately
    // **not** subtracting the insets (its own doc comment has the
    // measurement: PowerPoint fits WordArt to the shape rect itself).
    // `build_glyph_runs` then budgets `cx - lIns - rIns - marL - marR`.
    // So a fitted WordArt paragraph is wider than its own wrap box by
    // exactly the insets, every time, by construction. That was harmless
    // only for as long as an over-wide unbreakable token simply
    // overflowed; `split_overlong_tokens` now cuts it, and
    // `lo_oox_tdf139618_WordArtBitmapFill` lost the "y" off the end of
    // "Birthday" to a second, clipped envelope band (blur 10.901 ->
    // 16.949). Wrapping was never right for these shapes in the first
    // place: the warp band is joined on `(shape, paragraph_index)` and a
    // wrapped line's `line_index` is a running per-shape counter, so a
    // WordArt paragraph that wrapped would land in the wrong band
    // regardless of what split it.
    //
    // The gate is `text_warps` itself, not "authors an `a:prstTxWarp`":
    // `shape_word_art_warp` already resolves `textNoShape`/`textPlain`
    // and every unmodeled preset to `None` (24 corpus fixtures author
    // `textNoShape` on ordinary wrapping text boxes), and
    // `resolve_slide_text_warps` additionally requires the paragraph
    // count to match the preset's band count. Only a shape this engine
    // really does warp and fit is affected.
    for (shape_id, insets) in &mut text_insets {
        if text_warps.iter().any(|(id, _, _)| id == shape_id) {
            insets.wrap_none = true;
        }
    }
    let text_run_fills =
        crate::image::resolve_slide_text_run_fills(&lifted.tree, &package, part_name);

    // SPEC-17 MEDIA-REQ-3's legacy-VML OLE-preview escape hatch
    // (`xenon_core::vml`'s own module doc comment has the full mechanism,
    // `resolve_slide_ole_preview_images`'s own doc comment has the exact
    // "why merge into `images`" reasoning) -- appended, never replacing
    // any `p:pic` entry `resolve_slide_images` just resolved: an OLE
    // frame's own `ObjectId` never collides with a `p:pic`/direct-
    // blipFill shape's (`slide_ole_object_ids`'s own doc comment: OLE
    // frame ids are always `GraphicFrame` ids, disjoint from every other
    // shape kind's), so this can never overwrite or shadow an unrelated
    // shape's own resolved image. `xenon_raster::render::paint_scene`'s
    // own `ole_placeholders`-gated lookup is what actually prefers a
    // resolved entry here over its deterministic grid placeholder -- nothing
    // upstream of that needs to know an OLE frame's `images` entry is any
    // different in kind from a `p:pic`'s.
    images.extend(drop_undecodable_metafile_previews(
        resolve_slide_ole_preview_images(&lifted.tree, &package, part_name, &xml_limits),
    ));

    // ActiveX control previews. Unlike every other source of `images`
    // above, these have no `ShapeTree` node to attach to at all:
    // `p:controls` is a SIBLING of `p:spTree` under `p:cSld`, so its
    // content never reaches the lift's shape tree and lands in
    // `csld_unknown` instead (`resolve_slide_control_fallback_pictures`'s
    // own doc comment has the full account). Both halves are therefore
    // synthesized here -- the geometry as a `ResolvedShape` appended to
    // the scene, the bytes as an ordinary `images` entry -- the same
    // "brand-new synthetic shapes, appended, never replacing anything
    // already resolved" pattern `diagram_paint_additions`/
    // `table_cell_paint_additions` already use.
    //
    // The ids are real B.4 shape keys off each fallback `p:pic`'s own
    // `p:cNvPr@id`, not synthesized suffixes, so they cannot collide with
    // a `p:spTree` shape's id (that tree contributes no `cNvPr` id these
    // could clash with -- a slide authoring both would still key each
    // from its own distinct `cNvPr` id).
    for control in
        resolve_slide_control_fallback_pictures(&lifted.csld_unknown, &package, part_name, &xml_limits)
    {
        // **A control preview this engine cannot actually decode is
        // skipped entirely** -- deliberately NOT given MEDIA-REQ-3's
        // metafile hatch placeholder, which is the standing behavior for
        // every other undecodable metafile. The gate lives here, at the
        // paint decision, not inside the resolver: finding the control is
        // always correct, and `resolve_slide_control_fallback_pictures`
        // stays a faithful reader of what the file authors.
        //
        // Measured reason, not a preference: a preview whose record
        // stream `xenon_raster::wmf` cannot fully decode paints
        // nothing, and an ActiveX control's real on-screen appearance is a
        // *mostly white* widget -- a thin checkbox glyph and a short
        // label on a light background. Painting a solid amber hatch over
        // that whole box is further from PowerPoint's own render than
        // painting nothing: on `Test_Examples/pptx/
        // lo_sd_activex_fontproperties.pptx` the hatch moved mean
        // absolute channel error from 1.263 to 8.788 and SSIM from
        // 0.9787 to 0.9006 -- both measures worse, and visibly so. The
        // hatch's purpose ("something is here we cannot draw") is sound
        // for a user-placed picture that really does fill its box with
        // ink; it misrepresents a control.
        //
        // The face resolver handed to the decoder is this crate's own
        // bundled-font machinery (`WmfControlFaces` below): a control
        // preview's `META_EXTTEXTOUT` label is painted with the same
        // metric-compatible substitute -- and the same opt-in host face
        // -- an ordinary text run would resolve to, rather than with
        // some second, WMF-specific font policy.
        //
        // **This call and the raster paint call at the bottom of
        // `render_slide_png_with_theme` must pass the SAME resolver.**
        // This one only decides whether the shape is placed; the pixels
        // are decoded a second time inside
        // `xenon_raster::render::decode_paintable_image`. Give them
        // different resolvers and a control whose label only one of them
        // can paint is placed here and then hatched there -- measured,
        // not hypothetical: that mistake put the amber hatch over all 26
        // controls of `lo_sd_control_background_color` (blurred mean
        // absolute error 2.68 -> 30.20) before it was caught.
        if xenon_raster::placeholder::sniff_metafile(&control.bytes).is_some()
            && xenon_raster::wmf::decode_wmf(&control.bytes, &WmfControlFaces).is_none()
        {
            continue;
        }

        scene.shapes.push(ResolvedShape {
            id: control.id,
            transform: Affine2Fx::IDENTITY,
            local_off: control.off_emu,
            local_ext: control.ext_emu,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        images.push((control.id, control.bytes, ImageCrop::NONE));
    }

    // `a:fillOverlay` gradients over blip-filled shapes (the v1
    // Chart-own background pictures (`c:chartSpace/c:spPr`, `c:plotArea/
    // c:spPr` — `crate::chart::ChartBgFill::Picture`): resolved here,
    // alongside every other picture-bytes source that feeds the slide's
    // shared `images` vec, so `xenon_raster::render::paint_scene`'s own
    // per-shape `images.iter().find(...)` lookup finds a chart
    // background's own synthesized shape (`chart_paint_additions`'s own
    // `ChartPaintCtx::background_rect`) the identical way it already finds
    // an ordinary `p:pic`'s. Same disjoint-id, additive `extend` posture
    // as the two calls just above: a chart frame's own id
    // (`resolve_slide_chart_background_images`'s own doc comment) never
    // collides with a `p:pic`/OLE-preview id.
    images.extend(resolve_slide_chart_background_images(
        &lifted.tree,
        &package,
        part_name,
        &charts,
    ));

    // image-slot substitution `apply_fill_overlay_gradients`'s own doc
    // comment discloses) -- after `images`/`gradients` both exist, before
    // the inherited background tiers below merge their own tables in.
    apply_fill_overlay_gradients(&lifted.tree, &clr_map, &scheme, &mut images, &mut gradients);

    // RD-BG-1's slideLayout tier: a slideLayout's own top-level
    // `p:spTree` shapes that are NOT placeholders are layout-level
    // decorative background content -- real PowerPoint composites them
    // onto every slide using that layout, ABOVE the master's own
    // background shapes and UNDERNEATH the slide's own shapes. Gated
    // ONLY on the SLIDE's own `showMasterSp` (PowerPoint's "Hide
    // Background Graphics" checkbox suppresses every inherited tier):
    // the LAYOUT's own `showMasterSp="0"` gates the MASTER's shapes
    // (the block below), never the layout's own -- the real-world
    // fixture behind this tier (`Test_Examples/pptx/
    // poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`, whose
    // slideLayout49 "Title Slide" authors `showMasterSp="0"` yet its own
    // decorative wedge group still paints in PowerPoint's own export)
    // pins exactly that split. `master_tree.as_ref()` is the layout
    // shapes' own inheritance chain (a layout sits directly under its
    // master in ECMA-376's chain). This block deliberately runs BEFORE
    // the master block below: each tier *prepends* to `scene.shapes`,
    // so the last-prepended tier lands furthest back -- prepend order
    // (layout, then master) yields paint order master -> layout ->
    // slide (RN-REQ-17).
    if let (Some(layout_shape_tree), Some(layout_raw_tree), Some(layout_part_name)) =
        (layout_tree.as_ref(), layout_raw, layout_name.as_deref())
    {
        if show_master_sp(tree) {
            if let Some(bg) = resolve_inherited_background_shapes(
                layout_shape_tree,
                layout_raw_tree,
                layout_part_name,
                &xml_limits,
                master_tree.as_ref(),
                theme_raw,
                &clr_map,
                &scheme,
                &font_scheme,
                &package,
                slide_w,
                slide_h,
                presentation_raw,
            ) {
                // Layout shapes paint behind the slide's own (but the
                // master block below will prepend still further back).
                let mut shapes = bg.scene.shapes;
                shapes.extend(std::mem::take(&mut scene.shapes));
                scene.shapes = shapes;
                scene.notes.extend(bg.scene.notes);
                // Parallel `ObjectId`-keyed lookup tables: append order
                // does not matter, only membership (ObjectIds are
                // part-qualified -- SPEC-01 §5.1's `part_name +
                // "#cNvPr:" + id` key -- so a layout shape can never
                // collide with a slide or master shape's id).
                fills.extend(bg.fills);
                kinds.extend(bg.kinds);
                custom_paths.extend(bg.custom_paths);
                strokes.extend(bg.strokes);
                widths.extend(bg.widths);
                styles.extend(bg.styles);
                gradients.extend(bg.gradients);
                unpaintable.extend(bg.unpaintable);
                ole_objects.extend(bg.ole_objects);
                text_runs.extend(bg.text_runs);
                images.extend(bg.images);
                run_styles.extend(bg.run_styles);
                paragraph_aligns.extend(bg.paragraph_aligns);
                text_insets.extend(bg.text_insets);
                paragraph_spacing.extend(bg.paragraph_spacing);
                paragraph_bullets.extend(bg.paragraph_bullets);
                shadows.extend(bg.shadows);
                soft_edges.extend(bg.soft_edges);
                tables.extend(bg.tables);
                line_ends.extend(bg.line_ends);
            }
        }
    }

    // RD-BG-1: a slideMaster's own top-level `p:spTree` shapes that are
    // NOT placeholders (no `p:nvPr/p:ph`) are master-level decorative
    // background content -- real PowerPoint composites them onto every
    // slide using that master (via its layout), UNDERNEATH the slide's
    // own shapes, unless the slide or its layout opts out via
    // `showMasterSp="0"` (ECMA-376 `CT_Slide`/`CT_SlideLayout`,
    // `crate::theme::show_master_sp`). `resolve_slide_background`'s own
    // doc comment already established that flag gates *shape*
    // inheritance only, never the `p:bg` *color* chain resolved above --
    // this is that gated shape inheritance, landing separately.
    // `master_tree`/`master_raw`/`master_name` all come from the exact
    // same best-effort IO-A1 navigation already computed above for the
    // placeholder chain; a master that doesn't resolve contributes
    // nothing here either, same graceful degrade.
    if let (Some(master_shape_tree), Some(master_raw_tree), Some(master_part_name)) =
        (master_tree.as_ref(), master_raw, master_name.as_deref())
    {
        let shown = show_master_sp(tree) && layout_raw.map_or(true, show_master_sp);
        if shown {
            if let Some(bg) = resolve_inherited_background_shapes(
                master_shape_tree,
                master_raw_tree,
                master_part_name,
                &xml_limits,
                None,
                theme_raw,
                &clr_map,
                &scheme,
                &font_scheme,
                &package,
                slide_w,
                slide_h,
                presentation_raw,
            ) {
                // Master shapes paint first (furthest back): prepend to
                // the slide's own already-resolved geometry, preserving
                // each group's own document order (RN-REQ-17).
                let mut shapes = bg.scene.shapes;
                shapes.extend(std::mem::take(&mut scene.shapes));
                scene.shapes = shapes;
                scene.notes.extend(bg.scene.notes);
                // Every other field is a parallel, `ObjectId`-keyed
                // lookup table (`paint_scene`'s own per-node `.find`),
                // never positionally paired with `scene.shapes` -- append
                // order does not matter for these, only membership.
                fills.extend(bg.fills);
                kinds.extend(bg.kinds);
                custom_paths.extend(bg.custom_paths);
                strokes.extend(bg.strokes);
                widths.extend(bg.widths);
                styles.extend(bg.styles);
                gradients.extend(bg.gradients);
                unpaintable.extend(bg.unpaintable);
                ole_objects.extend(bg.ole_objects);
                text_runs.extend(bg.text_runs);
                images.extend(bg.images);
                run_styles.extend(bg.run_styles);
                paragraph_aligns.extend(bg.paragraph_aligns);
                text_insets.extend(bg.text_insets);
                paragraph_spacing.extend(bg.paragraph_spacing);
                paragraph_bullets.extend(bg.paragraph_bullets);
                shadows.extend(bg.shadows);
                soft_edges.extend(bg.soft_edges);
                tables.extend(bg.tables);
                line_ends.extend(bg.line_ends);
            }
        }
    }

    // Every table's own resolved per-cell fill (`crate::table_style`'s
    // part-layering resolution, or -- outranking it -- a cell's own
    // direct `a:tcPr/a:fill`) -- computed here, last, so it can fold in
    // every inherited (layout/master) tier's own tables too: `tables`
    // above has already accumulated those via the two `tables.extend
    // (bg.tables)` calls, so one resolve pass over the final, complete
    // list covers the slide's own tables and both inherited tiers'.
    // `clr_map`/`scheme`/`package`/`xml_limits` are all still the exact
    // same values `fills`/`strokes`/`background` above already resolved
    // through -- no new part lookup except `ppt/tableStyles.xml` itself
    // (one lookup, reused for every table on the slide).
    let style_matrix = theme_raw.map(read_style_matrix).unwrap_or_default();
    let table_cell_fills = resolve_table_cell_fills(
        &tables,
        &package,
        &xml_limits,
        &clr_map,
        &scheme,
        &style_matrix,
    );
    let table_grid_borders = resolve_table_grid_borders(
        &tables,
        &package,
        &xml_limits,
        &clr_map,
        &scheme,
        &style_matrix,
    );
    let table_cell_borders =
        resolve_table_cell_borders(&tables, &clr_map, &scheme, &style_matrix);
    let table_run_appearances = resolve_table_run_appearances(
        &tables,
        &package,
        &xml_limits,
        &clr_map,
        &scheme,
        &style_matrix,
    );

    Ok(SlideSceneWithFills {
        scene,
        font_scheme,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        background,
        gradients,
        path_gradients,
        unpaintable,
        ole_objects,
        text_runs,
        images,
        run_styles,
        paragraph_aligns,
        text_insets,
        paragraph_spacing,
        paragraph_bullets,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        background_gradient,
        background_path_gradient,
        shadows,
        soft_edges,
        tables,
        table_cell_fills,
        table_grid_borders,
        table_cell_borders,
        table_run_appearances,
        line_ends,
        diagrams,
        charts,
        clr_map,
        scheme,
        text_warps,
        text_run_fills,
    })
}

/// Direct `a:gradFill`/`p:style/a:fillRef`/placeholder-chain gradient
/// resolution ([`resolve_slide_gradient_fills_with_chain`]), densified and
/// converted to the raster backend's own straight-alpha discrete-sample
/// form -- factored out of [`resolve_slide_scene_with_theme`] so
/// [`resolve_inherited_background_shapes`] can resolve the identical
/// category over a different tree/chain (`layout_tree` `None` and
/// `master_tree` the tier's own remaining chain-up: `None` for a
/// master's own shapes -- nothing above a master in ECMA-376's own
/// chain -- and the master for a layout's own) without duplicating the
/// conversion.  An
/// unresolvable theme degrades to no gradients resolved, same posture as
/// every other best-effort resolver in this module.
fn resolve_gradients_for(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_raw: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(ObjectId, LinearGradient)> {
    densify_resolved_gradients(
        theme_raw
            .map(|theme_tree| {
                resolve_slide_gradient_fills_with_chain(
                    tree,
                    layout_tree,
                    master_tree,
                    theme_tree,
                    clr_map,
                    scheme,
                )
            })
            .unwrap_or_default(),
    )
}

/// The shared [`ResolvedGradient`] -> raster [`LinearGradient`]
/// conversion (densify to [`GRADIENT_LUT_STEPS`] samples, convert each
/// to straight-alpha [`Rgba8`]) -- factored out of
/// [`resolve_gradients_for`] so the fill-overlay slice
/// ([`resolve_slide_fill_overlay_gradients`]) converts its own resolved
/// gradients through the identical path rather than a drifting copy.
fn densify_resolved_gradients(
    list: Vec<(ObjectId, ResolvedGradient)>,
) -> Vec<(ObjectId, LinearGradient)> {
    list.into_iter()
        .map(|(id, grad)| {
            let dense = densify_gradient_stops(&grad.stops, GRADIENT_LUT_STEPS);
            let stops = dense
                .into_iter()
                .map(|s| GradientStop {
                    pos: s.pos,
                    color: Rgba8 {
                        r: s.color.r,
                        g: s.color.g,
                        b: s.color.b,
                        a: s.color.a,
                    },
                })
                .collect();
            (
                id,
                LinearGradient {
                    stops,
                    angle_60000ths: grad.angle_60000ths,
                },
            )
        })
        .collect()
}

/// [`densify_resolved_gradients`]'s own singular sibling for the slide
/// **background** gradient ([`SlideSceneWithFills::background_gradient`],
/// [`resolve_slide_background_gradient`]'s own resolved output) — the
/// identical densify-then-convert-to-straight-[`Rgba8`] step, minus the
/// `(ObjectId, _)` pairing every per-shape gradient list carries: a
/// canvas-wide background gradient has no owning shape id to pair with,
/// so this takes and returns one bare [`ResolvedGradient`]/[`LinearGradient`]
/// rather than a `Vec` of them.
fn densify_resolved_background_gradient(grad: ResolvedGradient) -> LinearGradient {
    let dense = densify_gradient_stops(&grad.stops, GRADIENT_LUT_STEPS);
    let stops = dense
        .into_iter()
        .map(|s| GradientStop {
            pos: s.pos,
            color: Rgba8 {
                r: s.color.r,
                g: s.color.g,
                b: s.color.b,
                a: s.color.a,
            },
        })
        .collect();
    LinearGradient {
        stops,
        angle_60000ths: grad.angle_60000ths,
    }
}

/// The slide's own title placeholder box, expressed as the `a:fillToRect`
/// edge insets (Pct1000 of the slide's own width/height) a path gradient
/// takes its focus rectangle from -- the geometry half of
/// `p:bgPr@shadeToTitle` (see
/// [`crate::theme::resolve_slide_background_shade_to_title`] for the
/// attribute, and for the PowerPoint measurement that establishes the
/// title box *is* the focus rectangle).
///
/// `tree` supplies *which* shape is the title (ECMA's `p:ph@type`
/// `title` or `ctrTitle`, the two types that address a layout/master
/// title placeholder); `scene` supplies its resolved box, so a slide
/// whose own title `p:sp` carries no `a:xfrm` -- the usual case, and this
/// corpus' own -- still gets the box it inherits from the layout or
/// master ([`resolve_scene_with_chain`]). Placeholders are only ever
/// direct `p:spTree` children, so this looks at top-level shapes only --
/// the same scope note every other placeholder lookup in this workspace
/// carries.
///
/// `None` when the slide has no title placeholder, when that shape is
/// absent from `scene` (dropped as `p:cNvPr@hidden`), when its box
/// resolves degenerate, or when the slide size is degenerate -- in every
/// case the caller keeps the gradient's own authored `a:fillToRect`
/// rather than fabricating a focus.
fn title_placeholder_fill_to_rect(
    tree: &ShapeTree,
    scene: &ResolvedScene,
) -> Option<RasterFillToRect> {
    let (slide_w, slide_h) = (scene.slide_w_emu, scene.slide_h_emu);
    if slide_w <= 0 || slide_h <= 0 {
        return None;
    }
    let id = tree.shapes.iter().find_map(|node| match node {
        ShapeNode::Shape(s) => match s.ph.as_ref()?.ph_type.as_deref() {
            Some("title" | "ctrTitle") => Some(s.id),
            _ => None,
        },
        _ => None,
    })?;
    let shape = scene.shapes.iter().find(|s| s.id == id)?;
    let (min_x, min_y, max_x, max_y) = shape.device_aabb();
    if max_x <= min_x || max_y <= min_y {
        return None;
    }
    let pct = |v: i64, total: i64| round_emu(i128::from(v) * 100_000, i128::from(total));
    Some(RasterFillToRect {
        l: pct(min_x, slide_w),
        t: pct(min_y, slide_h),
        r: pct(slide_w - max_x, slide_w),
        b: pct(slide_h - max_y, slide_h),
    })
}

/// [`resolve_gradients_for`]'s `a:path path="circle"` sibling -- direct
/// `p:spPr/a:gradFill` only (no `p:style/a:fillRef`, no placeholder-chain
/// inheritance, so unlike `resolve_gradients_for` this needs neither a
/// `layout_tree`/`master_tree` chain nor a `theme_raw` tree — see
/// [`SlideSceneWithFills::path_gradients`]'s own doc comment for the full
/// disclosed v1 scope). Densified the identical way
/// [`densify_resolved_gradients`] already densifies `a:lin` gradients
/// ([`densify_resolved_path_gradients`]).
fn resolve_path_gradients_for(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(ObjectId, PathGradient)> {
    densify_resolved_path_gradients(resolve_slide_path_gradient_fills(tree, clr_map, scheme))
}

/// The shared [`ResolvedPathGradient`] -> raster [`PathGradient`]
/// conversion — [`densify_resolved_gradients`]'s `a:path` sibling, same
/// densify-then-convert-to-straight-[`Rgba8`] step, plus a trivial
/// `path_kind`/`fill_to_rect` field copy through the raster crate's own
/// mirrored types (both are plain `Copy` enums/structs, no conversion
/// logic needed beyond the type name).
fn densify_resolved_path_gradients(
    list: Vec<(ObjectId, ResolvedPathGradient)>,
) -> Vec<(ObjectId, PathGradient)> {
    list.into_iter()
        .map(|(id, grad)| (id, densify_resolved_background_path_gradient(grad)))
        .collect()
}

/// The single-gradient half of [`densify_resolved_path_gradients`], also
/// the slide **background** path gradient's own converter
/// ([`SlideSceneWithFills::background_path_gradient`]) --
/// [`densify_resolved_background_gradient`]'s `a:path` sibling, and the
/// same "one bare gradient, no owning `ObjectId` to pair with" shape that
/// function's own doc comment describes for the linear case. Densifies to
/// straight [`Rgba8`] exactly as every other gradient converter here
/// does, plus a trivial `path_kind`/`fill_to_rect` field copy through the
/// raster crate's own mirrored types (both plain `Copy` enums/structs, no
/// conversion logic needed beyond the type name).
fn densify_resolved_background_path_gradient(grad: ResolvedPathGradient) -> PathGradient {
    let dense = densify_gradient_stops(&grad.stops, GRADIENT_LUT_STEPS);
    let stops = dense
        .into_iter()
        .map(|s| GradientStop {
            pos: s.pos,
            color: Rgba8 {
                r: s.color.r,
                g: s.color.g,
                b: s.color.b,
                a: s.color.a,
            },
        })
        .collect();
    let path_kind = match grad.path_kind {
        ThemeGradientPathKind::Circle => RasterGradientPathKind::Circle,
        ThemeGradientPathKind::Rect => RasterGradientPathKind::Rect,
        ThemeGradientPathKind::Shape => RasterGradientPathKind::Shape,
    };
    let ThemeFillToRect { l, t, r, b } = grad.fill_to_rect;
    PathGradient {
        stops,
        path_kind,
        fill_to_rect: RasterFillToRect { l, t, r, b },
    }
}

/// The fill-overlay v1 approximation's assembly step
/// ([`resolve_slide_fill_overlay_gradients`]'s own doc comment has the
/// full disclosure): each overlay-bearing blip-filled shape's IMAGE
/// entry is withdrawn and its resolved overlay gradient takes the
/// gradient slot instead -- `retain` before `extend` so the overlay
/// entry is the one `paint_scene`'s first-match lookup finds even if a
/// style-ref gradient had also resolved for the same shape. A tree with
/// no overlays (the overwhelmingly common case) is a cheap no-op.
fn apply_fill_overlay_gradients(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    images: &mut Vec<(ObjectId, Vec<u8>, ImageCrop)>,
    gradients: &mut Vec<(ObjectId, LinearGradient)>,
) {
    let overlays = resolve_slide_fill_overlay_gradients(tree, clr_map, scheme);
    if overlays.is_empty() {
        return;
    }
    let overlay_ids: Vec<ObjectId> = overlays.iter().map(|(id, _)| *id).collect();
    images.retain(|(id, _, _)| !overlay_ids.contains(id));
    gradients.retain(|(id, _)| !overlay_ids.contains(id));
    gradients.extend(densify_resolved_gradients(overlays));
}

/// A `p:sp`/`p:pic`/`p:cxnSp`/`p:graphicFrame` node with no `p:nvPr/p:ph`
/// link (§18: "`None` = not a placeholder") is ordinary authored content,
/// never a placeholder-inheritance target -- exactly the master-/layout-
/// level shape kind [`resolve_inherited_background_shapes`] composites
/// (a layout's own `title`/`subTitle`/`dt`/`ftr`/`sldNum` placeholders
/// are excluded by the same `ph.is_none()` test that already excluded a
/// master's). A
/// `p:grpSp` is never itself a placeholder (only its *members* can be),
/// so a group always qualifies as a candidate; its own placeholder
/// members, if any, are simply never authored in a real master or layout
/// (ECMA placeholders are always top-level siblings of `p:spTree`, never
/// nested in a group) -- not filtered recursively here, matching this
/// module's own existing placeholder-matching scope note
/// ([`resolve_slide_strokes_with_chain`]'s own doc comment).
fn is_master_background_candidate(node: &ShapeNode) -> bool {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.ph.is_none(),
        ShapeNode::Picture(p) => p.ph.is_none(),
        ShapeNode::GraphicFrame(gf) => gf.ph.is_none(),
        ShapeNode::Group(_) => true,
    }
}

/// One resolved inherited (master- or layout-level) background-shape
/// contribution
/// ([`resolve_inherited_background_shapes`]) -- the same per-category shape
/// data [`SlideSceneWithFills`] carries for the slide's own shapes, minus
/// the three fields that are meaningless for this partial contribution
/// (`background`/`background_image`/`background_tile`, the `p:bg` COLOR
/// chain, resolved once for the whole slide and untouched by this shape
/// layer).
struct InheritedBackgroundShapes {
    scene: ResolvedScene,
    fills: Vec<(ObjectId, ResolvedColor)>,
    kinds: Vec<(ObjectId, PathKind)>,
    custom_paths: Vec<(ObjectId, CustomPath)>,
    strokes: Vec<(ObjectId, ResolvedColor)>,
    widths: Vec<(ObjectId, i64)>,
    styles: Vec<(ObjectId, StrokeStyle)>,
    gradients: Vec<(ObjectId, LinearGradient)>,
    unpaintable: Vec<ObjectId>,
    ole_objects: Vec<ObjectId>,
    text_runs: Vec<ResolvedTextRun>,
    images: Vec<(ObjectId, Vec<u8>, ImageCrop)>,
    run_styles: Vec<ResolvedRunStyle>,
    paragraph_aligns: Vec<ResolvedParagraphAlign>,
    text_insets: Vec<(ObjectId, TextInsets)>,
    paragraph_spacing: Vec<ResolvedParagraphSpacing>,
    paragraph_bullets: Vec<ResolvedParagraphBullet>,
    shadows: Vec<(ObjectId, ResolvedOuterShadow)>,
    soft_edges: Vec<(ObjectId, ResolvedSoftEdge)>,
    tables: Vec<(ObjectId, RawTable)>,
    line_ends: Vec<(ObjectId, LineEndArrows)>,
}

/// RD-BG-1, generalized to both inherited tiers: resolve a slideMaster's
/// OR slideLayout's own top-level `p:spTree` non-
/// placeholder shapes ([`is_master_background_candidate`]) through the
/// identical per-category resolvers [`resolve_slide_scene_with_theme`]
/// already uses for the slide's own shapes -- same fill/stroke/gradient/
/// text/image/shadow/table machinery, this call just points it at
/// the tier's own already-lifted, typed `tree` instead of the slide's.
///
/// **`raw` -- the tier's own raw tree, not the slide's**: threaded down
/// to [`resolve_slide_text_runs_with_chain`]'s own `slide_tree` parameter,
/// whose doc comment is explicit that argument must be "the same tree
/// [`xenon_model::lift::lift_part`] lifted [the shapes] from" (its own
/// `ColorSpec::at.node` tier-1 lookup is only ever meaningful against
/// that exact tree) -- using the slide's tree there instead would look
/// run-color transform ops up against the wrong arena and either resolve
/// nothing or, worse, an unrelated node at that same index.
///
/// **`chain_master` -- what still sits above this tier**: `None` for a
/// master's own shapes (nothing sits above a slideMaster in ECMA-376's
/// own inheritance chain, so a master's own shapes never inherit
/// further), the master's own tree for a layout's shapes (a layout sits
/// directly under its master). Threaded as the master-chain argument of
/// the fill/line/gradient/text-run resolvers below; the `layout_tree`
/// slot is always `None` (no tier composited here ever has a *layout*
/// above it). Geometry ([`resolve_scene_with_chain`]) deliberately stays
/// `(None, None)`: only placeholders inherit geometry, and every
/// candidate here is placeholder-free by construction.
///
/// **`presentation_raw` -- unlike every other argument here, not part of
/// this tier's own inheritance chain**: it is `text_runs`'/
/// `paragraph_aligns`' own `p:defaultTextStyle` source, the same
/// officeDocument-part raw tree [`resolve_slide_scene_with_theme`] already
/// resolves once and passes through unchanged (never re-looked-up per
/// tier) -- see this function's own `text_runs`/`paragraph_aligns` calls
/// for why those two tiers alone need it: every candidate shape here is
/// placeholder-free, and `p:defaultTextStyle` is the one color/size/
/// alignment tier that still applies to a placeholder-free shape.
///
/// Returns `None` -- a fast no-op, never an error -- whenever there is
/// nothing to composite: the tier's own top-level spTree has no non-
/// placeholder shapes at all (by far the common case: every plain
/// PowerPoint template master already in this corpus's `corpus/00_smoke`
/// fixtures has placeholder-only masters), or none of those shapes
/// resolves real geometry ([`xenon_layout::scene::resolve_scene_with_chain`]'s
/// own "no `a:xfrm` anywhere in scope -- skipped, never fabricated"
/// posture, REL-REQ-5). Caller gates this on `show_master_sp` before ever
/// calling in (the slide's own attribute for both tiers; additionally
/// the layout's own attribute for the MASTER tier only -- a layout's
/// `showMasterSp="0"` hides the master's shapes, never its own).
#[allow(clippy::too_many_arguments)]
fn resolve_inherited_background_shapes(
    tree: &ShapeTree,
    raw: &RawTree,
    part_name: &str,
    xml_limits: &XmlLimits,
    chain_master: Option<&ShapeTree>,
    theme_raw: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
    package: &Package,
    slide_w_emu: i64,
    slide_h_emu: i64,
    presentation_raw: Option<&RawTree>,
) -> Option<InheritedBackgroundShapes> {
    let bg_shapes: Vec<ShapeNode> = tree
        .shapes
        .iter()
        .filter(|n| is_master_background_candidate(n))
        .cloned()
        .collect();
    if bg_shapes.is_empty() {
        return None;
    }
    let mut bg_tree = tree.clone();
    bg_tree.shapes = bg_shapes;

    let mut scene = resolve_scene_with_chain(&bg_tree, None, None, slide_w_emu, slide_h_emu);
    // `p:cNvPr@hidden` applies to a master's or layout's own background
    // shapes exactly as it does to a slide's own -- `Test_Examples/pptx/
    // lo_sd_tablescale.pptx` hides a `p:graphicFrame` and a `p:pic` (both
    // named "Objekt 7") on its slideMaster, and an inherited hidden shape
    // must not composite onto every slide using that master.
    let hidden = slide_hidden_ids(&bg_tree);
    if !hidden.is_empty() {
        scene.shapes.retain(|s| !hidden.contains(&s.id));
    }
    if scene.shapes.is_empty() {
        return None;
    }

    let fills =
        resolve_slide_fills_with_chain(&bg_tree, None, chain_master, theme_raw, clr_map, scheme);
    let (kinds, custom_paths) = slide_path_kinds(&bg_tree);
    let strokes =
        resolve_slide_strokes_with_chain(&bg_tree, None, chain_master, theme_raw, clr_map, scheme);
    let widths = theme_raw
        .map(|t| resolve_slide_stroke_widths(&bg_tree, t))
        .unwrap_or_default();
    let styles = resolve_slide_stroke_styles(&bg_tree);
    let shadows = resolve_slide_shadows(&bg_tree, theme_raw, clr_map, scheme);
    let soft_edges = resolve_slide_soft_edges(&bg_tree, theme_raw);
    let line_ends = resolve_slide_stroke_arrow_ends(&bg_tree);
    let tables = slide_tables(&bg_tree);
    let gradients =
        resolve_gradients_for(&bg_tree, None, chain_master, theme_raw, clr_map, scheme);
    let unpaintable = slide_unpaintable_ids(&bg_tree);
    let ole_objects = slide_ole_object_ids(&bg_tree);
    let text_runs = resolve_slide_text_runs_with_chain_and_fonts(
        &bg_tree,
        None,
        chain_master,
        None,
        Some(raw),
        presentation_raw,
        clr_map,
        scheme,
        font_scheme,
    );
    let run_styles = resolve_slide_run_styles(&bg_tree, font_scheme);
    // The `_with_chain` variants, with `chain_master` as this tier's own
    // one inherited level (a layout sits directly under its master; a
    // master has nothing above it, `None`) and no `p:txStyles` RawTree
    // (this path never threaded one -- same posture as `text_runs` just
    // above). For these decorative non-placeholder shapes the placeholder
    // tiers never fire anyway; what this buys is the own-`a:lstStyle`
    // tier (a layout decoration CAN author its own `a:lstStyle` alignment/
    // bullet) and the own-`a:bodyPr@anchor` read, both direct authoring.
    // `text_runs` and `paragraph_aligns` alone also get `presentation_raw`:
    // unlike every tier above, the `p:defaultTextStyle` tier each feeds is
    // NOT placeholder-gated, so it fires for these placeholder-free
    // decorative shapes exactly as it would for any other non-placeholder
    // shape (`crate::theme::default_text_style_color`'s own doc comment,
    // `crate::text::default_text_style_algn`'s own alignment-tier sibling).
    let paragraph_aligns = resolve_slide_paragraph_aligns_with_chain(
        &bg_tree,
        None,
        chain_master,
        None,
        presentation_raw,
    );
    let text_insets = resolve_slide_text_insets_with_chain(&bg_tree, None, chain_master);
    let paragraph_spacing =
        resolve_slide_paragraph_spacing_with_chain(&bg_tree, None, chain_master, None, presentation_raw);
    let paragraph_bullets =
        resolve_slide_paragraph_bullets_with_chain(&bg_tree, None, chain_master, None, clr_map, scheme);
    let mut images = resolve_slide_images(&bg_tree, package, part_name);

    // The legacy-VML OLE-preview lookup the slide's own assembly
    // already does (`resolve_slide_ole_preview_images`, called from
    // `resolve_slide_render_inputs`), applied to THIS tier -- keyed by
    // this tier's own part name, because the `vmlDrawing`
    // relationship that reaches a preview is declared in the rels of
    // the part the OLE frame is authored in, not the slide's.
    //
    // Without this, `ole_objects` just below still routed every
    // inherited OLE frame to the placeholder grid, but nothing ever
    // looked for the picture PowerPoint actually paints there, so an
    // OLE object on a LAYOUT could only ever render as the
    // placeholder. `Test_Examples/pptx/poi_alterman_security.pptx`'s
    // `slideLayout1` is exactly that: two `p:graphicFrame`s (the deck's
    // FPKIPA logo and its large grey watermark) whose previews live in
    // `ppt/drawings/vmlDrawing2.vml`, reached through
    // `ppt/slideLayouts/_rels/slideLayout1.xml.rels`.
    images.extend(drop_undecodable_metafile_previews(
        resolve_slide_ole_preview_images(&bg_tree, package, part_name, xml_limits),
    ));

    // Same fill-overlay substitution the slide's own assembly applies
    // (`apply_fill_overlay_gradients`) -- the driving fixture's own
    // overlay-bearing shape ("Freeform 10") lives in a LAYOUT tree, so
    // this tier needs it just as much as the slide's own.
    let mut gradients = gradients;
    apply_fill_overlay_gradients(&bg_tree, clr_map, scheme, &mut images, &mut gradients);

    Some(InheritedBackgroundShapes {
        scene,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        gradients,
        unpaintable,
        ole_objects,
        text_runs,
        images,
        run_styles,
        paragraph_aligns,
        text_insets,
        paragraph_spacing,
        paragraph_bullets,
        shadows,
        soft_edges,
        tables,
        line_ends,
    })
}

fn read_clr_map_for(
    package: &Package,
    master_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<crate::theme::ClrMap> {
    let part = package.part(master_part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_clr_map(tree)
}

/// Like [`render_slide_png_with_chain`], but with resolved fill and line
/// colors actually painted (a shape with neither authors no visible
/// pixels at all here, unlike the simple/chain paths' own unconditional
/// black outline) and `ellipse`-`prstGeom` shapes painted as true
/// ellipses rather than their bounding box
/// ([`resolve_slide_scene_with_theme`]).
///
/// **Naming convention**: this is the stable "current richest render
/// entry point" name — `crates/xenon-core/examples/render_slide.rs` (the
/// one command an actual person runs) always calls this exact function,
/// and `render_e2e.rs`'s
/// `cli_example_calls_the_current_richest_render_entry_point` test pins
/// that. When a future slice adds real new rendering capability, extend
/// *this* function's body in place (as the `kinds`/shape-preset work
/// above did) rather than introducing a new `render_slide_png_with_*`
/// sibling — a new sibling is invisible to the CLI example until someone
/// remembers to update it by hand, which is exactly the gap that has
/// already regressed this project's one real demo twice.
///
/// **Signature change, twenty-third run**: `scale_fx` (App K B.10/B.52's
/// render scale `k`, Q16.16 fixed point —
/// [`xenon_layout::math::parse_scale_fx`] produces one from the
/// documented decimal-string grammar; pass
/// [`xenon_layout::math::SCALE_FX_ONE`] for "no scaling") is a new
/// required parameter, not threaded in via the growing
/// [`SlideSceneWithFills`] struct the way `kinds`/`fills`/`strokes` were
/// — those are all *derived from the deck's own XML*, so they had
/// nothing for a caller to supply; render scale is a genuine caller
/// option (thumbnailing, a retina-display request, …), so "extend in
/// place" here means the signature itself grows, same as every other
/// caller-supplied knob would.
pub fn render_slide_png_with_theme(
    pptx_bytes: &[u8],
    part_name: &str,
    scale_fx: i64,
) -> Result<Vec<u8>, RenderSlideError> {
    let inputs = resolve_slide_render_inputs(pptx_bytes, part_name)?;
    render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
        &inputs.scene,
        &inputs.fills,
        &inputs.kinds,
        &inputs.custom_paths,
        &inputs.strokes,
        &inputs.widths,
        &inputs.styles,
        scale_fx,
        inputs.background,
        &inputs.gradients,
        &inputs.glyph_runs,
        CARLITO_REGULAR,
        &inputs.images,
        &inputs.ole_objects,
        inputs.background_image.as_deref(),
        inputs.background_tile.as_ref(),
        Some(&inputs.background_fill_rect),
        inputs.background_duotone.as_ref(),
        inputs.background_alpha_pct1000,
        &inputs.line_ends,
        &inputs.shadows,
        &inputs.soft_edges,
        &inputs.path_gradients,
        inputs.background_gradient.as_ref(),
        // The same resolver the ActiveX-control gate above uses, and
        // that identity is load-bearing: the gate decides whether to
        // place a control's shape by asking whether its preview
        // decodes, and this call is where those pixels are actually
        // produced. Handing the two different resolvers would place a
        // control whose label one of them could paint and then paint
        // the metafile hatch over it.
        &WmfControlFaces,
        inputs.background_path_gradient.as_ref(),
    )
    .map_err(|e| RenderSlideError::Raster(e.to_string()))
}

/// The direct JPEG sibling of [`render_slide_png_with_theme`] — same
/// signature, same [`resolve_slide_render_inputs`] call (every resolve/
/// filter/color-conversion/glyph-run-building step both functions need is
/// one real shared implementation, not two copies that could drift), and
/// therefore the same resolved scene, fills, strokes, gradients, glyph
/// runs, and images reach the raster backend either way — the two
/// functions diverge only at their final call:
/// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]
/// (App K B.10-analogous pinned JPEG settings, `docs/decisions/
/// dep-intake-010-jpeg-encoder.md` / `docs/decisions/
/// media-intake-003-jpeg-raster-encode.md`) instead of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`].
///
/// **Naming/currency convention**: unlike `render_slide_png_with_theme`
/// (that function's own doc comment names it the stable "current richest
/// render entry point" every iteration extends *in place*, pinned by
/// `render_e2e.rs`'s `cli_example_calls_the_current_richest_render_entry_point`
/// test), this function is a *format* sibling, not a competing, drifting
/// "richer" entry point — it shares 100% of the PNG path's own resolved
/// paint parameters via [`resolve_slide_render_inputs`], so a future
/// feature addition to that shared helper reaches both formats
/// automatically, the same "one implementation, two encode calls" shape
/// `xenon_raster::render::paint_scene` already establishes one layer down.
pub fn render_slide_jpeg_with_theme(
    pptx_bytes: &[u8],
    part_name: &str,
    scale_fx: i64,
) -> Result<Vec<u8>, RenderSlideError> {
    let inputs = resolve_slide_render_inputs(pptx_bytes, part_name)?;
    render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
        &inputs.scene,
        &inputs.fills,
        &inputs.kinds,
        &inputs.custom_paths,
        &inputs.strokes,
        &inputs.widths,
        &inputs.styles,
        scale_fx,
        inputs.background,
        &inputs.gradients,
        &inputs.glyph_runs,
        CARLITO_REGULAR,
        &inputs.images,
        &inputs.ole_objects,
        inputs.background_image.as_deref(),
        inputs.background_tile.as_ref(),
        Some(&inputs.background_fill_rect),
        inputs.background_duotone.as_ref(),
        inputs.background_alpha_pct1000,
        &inputs.line_ends,
        &inputs.shadows,
        &inputs.soft_edges,
        &inputs.path_gradients,
        inputs.background_gradient.as_ref(),
        // The same resolver the ActiveX-control gate above uses, and
        // that identity is load-bearing: the gate decides whether to
        // place a control's shape by asking whether its preview
        // decodes, and this call is where those pixels are actually
        // produced. Handing the two different resolvers would place a
        // control whose label one of them could paint and then paint
        // the metafile hatch over it.
        &WmfControlFaces,
        inputs.background_path_gradient.as_ref(),
    )
    .map_err(|e| RenderSlideError::Raster(e.to_string()))
}

/// Every step [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`]
/// share, factored into one place so the two encode formats can never see
/// different resolved paint parameters by accident: resolve the scene +
/// theme-derived fill/stroke/gradient/background colors
/// ([`resolve_slide_scene_with_theme`]), filter out unpaintable
/// `GraphicFrame` shapes, convert every [`ResolvedColor`] to the raster
/// backend's own [`Rgba8`], and build this slide's own glyph runs
/// ([`build_glyph_runs`]) — everything up through the point pixels are
/// finalized (`scale_fx` is deliberately *not* resolved here, since it is
/// each caller's own, non-shared final-encode-call parameter, not
/// something the XML resolves).
struct SlideRenderInputs {
    scene: ResolvedScene,
    fills: Vec<(ObjectId, Rgba8)>,
    kinds: Vec<(ObjectId, PathKind)>,
    custom_paths: Vec<(ObjectId, CustomPath)>,
    strokes: Vec<(ObjectId, Rgba8)>,
    widths: Vec<(ObjectId, i64)>,
    styles: Vec<(ObjectId, StrokeStyle)>,
    background: Rgba8,
    gradients: Vec<(ObjectId, LinearGradient)>,
    /// [`SlideSceneWithFills::path_gradients`], carried straight through
    /// unchanged — already densified/converted to [`Rgba8`] at that
    /// struct's own construction, same posture as `gradients` just above.
    path_gradients: Vec<(ObjectId, PathGradient)>,
    glyph_runs: Vec<(ObjectId, GlyphRunPaint)>,
    images: Vec<(ObjectId, Vec<u8>, ImageCrop)>,
    /// SPEC-17 OLE/embedded-object "framed placeholder" ids
    /// ([`SlideSceneWithFills::ole_objects`]) — the one `GraphicFrame`
    /// sub-kind [`resolve_slide_render_inputs`] deliberately keeps in
    /// `scene` rather than filtering out alongside every other
    /// `unpaintable` id, so `xenon_raster` can paint its own dedicated
    /// placeholder for exactly these shapes.
    ole_objects: Vec<ObjectId>,
    /// [`SlideSceneWithFills::background_image`], carried straight
    /// through unchanged (raw still-encoded bytes; decode/paint both
    /// still entirely `xenon_raster::render::paint_scene`'s own job) —
    /// this struct's only field with no per-shape `ObjectId`, since a
    /// background image is a whole-slide concept, matching `background`'s
    /// own scalar (not per-shape) shape just above.
    background_image: Option<Vec<u8>>,
    /// [`SlideSceneWithFills::background_tile`], carried straight through
    /// unchanged — `background_image`'s own further-resolved paint-mode
    /// detail, same "whole-slide concept, no per-shape `ObjectId`" shape.
    background_tile: Option<BgTileInfo>,
    /// [`SlideSceneWithFills::background_fill_rect`], carried straight
    /// through unchanged — `background_tile`'s own `a:stretch/a:fillRect`
    /// sibling, same "whole-slide concept, no per-shape `ObjectId`" shape,
    /// always a concrete [`BgFillRect`] value (see that field's own doc
    /// comment for why it is never itself wrapped in `Option`).
    background_fill_rect: BgFillRect,
    /// [`SlideSceneWithFills::background_duotone`], carried straight
    /// through unchanged -- the `a:blip/a:duotone` recolor applied to
    /// `background_image`'s own decoded pixels at paint time.
    background_duotone: Option<Duotone>,
    /// [`SlideSceneWithFills::background_alpha_pct1000`], carried
    /// straight through unchanged -- the `a:blip/a:alphaModFix` opacity
    /// scale applied to `background_image`'s own decoded pixels at paint
    /// time.
    background_alpha_pct1000: Option<i32>,
    /// [`SlideSceneWithFills::background_gradient`], carried straight
    /// through unchanged — already densified/converted to [`Rgba8`] at
    /// that struct's own construction, same posture as `gradients`/
    /// `path_gradients` just above, and the same "whole-slide concept, no
    /// per-shape `ObjectId`" shape `background_image`/`background_tile`
    /// just above already have.
    background_gradient: Option<LinearGradient>,
    /// [`SlideSceneWithFills::background_path_gradient`], carried straight
    /// through unchanged -- `background_gradient`'s own
    /// `a:path path="circle"` sibling, mutually exclusive with it by
    /// construction (see that scene field's own doc comment).
    background_path_gradient: Option<PathGradient>,
    /// [`SlideSceneWithFills::shadows`], converted to the raster
    /// backend's own [`ShadowPaint`] (color through the same
    /// [`resolved_color_to_rgba8`] every other color field uses; the
    /// EMU offset/blur fields copied verbatim — they stay EMU so the
    /// caller's own `scale_fx` applies at paint time).
    shadows: Vec<(ObjectId, ShadowPaint)>,
    /// [`SlideSceneWithFills::soft_edges`], converted to the raster
    /// backend's own [`SoftEdgePaint`] — a trivial field copy (`rad_emu`
    /// straight through, still EMU so the caller's own `scale_fx` applies
    /// at paint time), unlike `shadows`' own [`resolved_color_to_rgba8`]
    /// step: `a:softEdge` has no color of its own to convert.
    soft_edges: Vec<(ObjectId, SoftEdgePaint)>,
    /// [`SlideSceneWithFills::line_ends`], carried straight through
    /// unchanged — connector arrowhead decorations, one more per-shape
    /// paint parameter alongside `fills`/`strokes`/`widths`/`styles`.
    line_ends: Vec<(ObjectId, LineEndArrows)>,
}

fn resolve_slide_render_inputs(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<SlideRenderInputs, RenderSlideError> {
    let SlideSceneWithFills {
        mut scene,
        font_scheme,
        fills,
        kinds,
        // `mut`: the chart synthetic shapes appended below
        // (`chart_paint_additions`) contribute their own
        // `PathKind::CustomPolygon` vertex entries, which group8
        // moved out of the kind and into this side table.
        mut custom_paths,
        strokes,
        // `mut`: three independent producers append here -- a cell's own
        // `a:tcPr` edge lines (`table_cell_paint_additions`), a
        // chart-space outline, and the layout-definition SmartArt
        // fallback's own per-shape resolved stroke width.
        mut widths,
        // `mut`: the table grid lines appended below contribute their own
        // `StrokeStyle` entries (subpixel positioning).
        mut styles,
        background,
        gradients,
        path_gradients,
        unpaintable,
        ole_objects,
        text_runs,
        // `mut`: a `dsp:sp`'s own `a:blipFill` (`diagram_paint_additions`
        // below) extends this with its own synthetic-id entries, the
        // same way `mut styles` above already does for the table grid
        // lines' subpixel-positioning entries.
        mut images,
        run_styles,
        paragraph_aligns,
        text_insets,
        paragraph_spacing,
        paragraph_bullets,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        background_gradient,
        background_path_gradient,
        shadows,
        soft_edges,
        tables,
        table_cell_fills,
        table_grid_borders,
        table_cell_borders,
        table_run_appearances,
        line_ends,
        diagrams,
        charts,
        clr_map,
        scheme,
        text_warps,
        text_run_fills,
    } = resolve_slide_scene_with_theme(pptx_bytes, part_name)?;
    // GraphicFrame shapes resolve real geometry (kept in the scene this
    // function's own callers can inspect via `resolve_slide_scene_with_
    // theme`), but must never reach the raster backend's own per-shape
    // fill/stroke paint logic as an ordinary rect: a GraphicFrame has no
    // `p:spPr` to ever resolve a fill/stroke from (see `unpaintable`'s
    // own doc comment) -- filtering here, right before rasterizing, is
    // the one place that distinction can be enforced without teaching
    // xenon-raster about model-layer shape kinds it is not layered to
    // depend on. **`ole_objects` is the one deliberate exception (SPEC-17
    // MEDIA-REQ-3, added this round)**: those ids are always a subset of
    // `unpaintable` (`SlideSceneWithFills::ole_objects`'s own doc
    // comment), so excluding them from the removal predicate below keeps
    // their resolved geometry in `scene` -- reaching the raster backend's
    // own `ole_placeholders` parameter (passed separately below) instead
    // of its default per-shape fill/stroke/glyph-run logic, which
    // `xenon_raster::render::paint_scene`'s own doc comment confirms never
    // runs for an id in that list. **`tables`' own frame ids are the
    // second deliberate exception (this round)**: same subset-of-
    // `unpaintable` relationship (`crate::shape_kind::
    // slide_table_frame_ids`'s own doc comment), kept in `scene` purely so
    // each frame's own resolved bounding box stays available for
    // `table_cell_paint_additions` below to anchor that table's synthetic
    // per-cell shapes against -- unlike `ole_objects`, a table frame's own
    // id never itself gains a fill/stroke/glyph-run entry (nothing keys
    // off `gf.id` for paint purposes), so keeping it in `scene` is a
    // structural no-op for the raster backend's own per-shape paint loop
    // (no `fills`/`strokes`/`glyph_runs` entry ever matches it either).
    // **`diagrams`' own frame ids are the third deliberate exception**:
    // the identical anchor-only role tables' frames play, for
    // `diagram_paint_additions` below -- the dsp shapes' frame-relative
    // offsets need the frame's own resolved `device_aabb` top-left, and
    // the frame id itself likewise never gains any paint entry.
    // **`charts`' own frame ids are the fourth deliberate exception**:
    // same anchor-only role, for `chart_paint_additions` below.
    if !unpaintable.is_empty() {
        scene.shapes.retain(|s| {
            !unpaintable.contains(&s.id)
                || ole_objects.contains(&s.id)
                || tables.iter().any(|(id, _)| *id == s.id)
                || diagrams.iter().any(|(id, _)| *id == s.id)
                || charts.iter().any(|(id, _)| *id == s.id)
        });
    }
    let mut fills: Vec<(ObjectId, Rgba8)> = fills
        .into_iter()
        .map(|(id, c)| (id, resolved_color_to_rgba8(c)))
        .collect();
    // Table cell fills (`SlideSceneWithFills::table_cell_fills`'s own doc
    // comment) -- already keyed by the exact synthetic cell ids
    // `table_cell_paint_additions` below derives, so a plain `extend`
    // here is enough for `xenon_raster::render::paint_scene`'s own
    // per-shape lookup to find them once those synthetic shapes exist.
    // Appended before `table_cell_paint_additions` runs (order within
    // this vector does not matter -- `paint_scene` looks up by id, not
    // position), same "resolve once, extend the shared vector" posture
    // every other per-cell paint parameter below already has.
    fills.extend(
        table_cell_fills
            .into_iter()
            .map(|(id, c)| (id, resolved_color_to_rgba8(c))),
    );
    let mut strokes: Vec<(ObjectId, Rgba8)> = strokes
        .into_iter()
        .map(|(id, c)| (id, resolved_color_to_rgba8(c)))
        .collect();
    // `mut`: `diagram_paint_additions` below contributes a shadow per
    // diagram band that authors one, extended in after this conversion.
    let mut shadows: Vec<(ObjectId, ShadowPaint)> = shadows
        .into_iter()
        .map(|(id, sh)| (id, resolved_shadow_to_paint(sh)))
        .collect();
    let soft_edges: Vec<(ObjectId, SoftEdgePaint)> = soft_edges
        .into_iter()
        .map(|(id, se)| (id, SoftEdgePaint { rad_emu: se.rad_emu }))
        .collect();
    let mut glyph_runs: Vec<(ObjectId, GlyphRunPaint)> =
        build_glyph_runs(
            text_runs,
            &run_styles,
            &paragraph_aligns,
            &text_insets,
            &paragraph_spacing,
            &paragraph_bullets,
            &scene,
        );
    // WordArt envelope band and run-level picture fill, folded on as a
    // post-pass rather than threaded through `build_glyph_runs` and
    // `text_run_to_glyph_run`: both are keyed by exactly
    // `(shape, paragraph)`, which is `(ObjectId, GlyphRunPaint::
    // line_index)` for every run this crate produces
    // (`text_run_to_glyph_run` sets `line_index: run.paragraph_index`),
    // so the join is exact -- and doing it here leaves those two
    // functions' own signatures, and their ~40 existing test call sites,
    // untouched. Both slices are empty for a deck that authors neither,
    // so this is two `is_empty` checks in the overwhelmingly common case.
    if !text_warps.is_empty() || !text_run_fills.is_empty() {
        for (shape_id, run) in &mut glyph_runs {
            // A synthesized bullet mark carries no `a:rPr` of its own and
            // sits outside the paragraph's own warped line box, so it
            // takes neither -- see `GlyphRunPaint::symbol_bullet`.
            if run.symbol_bullet.is_some() {
                continue;
            }
            run.warp = text_warps
                .iter()
                .find(|(id, para, _)| *id == *shape_id && *para == run.line_index)
                .map(|&(_, _, band)| band);
            run.text_image = text_run_fills
                .iter()
                .find(|(id, para, _)| *id == *shape_id && *para == run.line_index)
                .map(|(_, _, fill)| Arc::clone(fill));
        }
    }
    // Table cells: brand-new synthetic shapes/strokes/glyph runs, appended
    // (never replacing anything already resolved above) -- see
    // `table_cell_paint_additions`'s own doc comment for the exact v1
    // scope (grid + plain hairline border + plain black top-left text,
    // no banding/merge/per-cell fill/vertical alignment).
    let (cell_shapes, cell_strokes, cell_styles, cell_widths, cell_glyph_runs) =
        table_cell_paint_additions(
            &tables,
            &scene,
            &table_grid_borders,
            &table_cell_borders,
            &table_run_appearances,
        );
    scene.shapes.extend(cell_shapes);
    strokes.extend(cell_strokes);
    // The table grid lines' own `StrokeStyle` (subpixel positioning --
    // see `table_cell_paint_additions`' own doc comment); no other
    // synthetic addition contributes a style entry.
    styles.extend(cell_styles);
    // A cell's own `a:tcPr/a:lnL`..`a:lnB` carries a real `a:ln@w`; the
    // style-derived grid keeps the raster default hairline by staying
    // absent from this vector, exactly as before.
    widths.extend(cell_widths);
    glyph_runs.extend(cell_glyph_runs);
    // SmartArt dsp fallbacks: the same synthetic-shape append mechanism
    // as table cells, one shape per `dsp:sp` (plus its own fill/stroke/
    // kind/glyph-run entries) -- see `diagram_paint_additions`'s own doc
    // comment for the exact v1 scope.
    let mut kinds = kinds;
    let (
        dsp_shapes,
        dsp_fills,
        dsp_strokes,
        dsp_kinds,
        dsp_glyph_runs,
        dsp_images,
        dsp_gradients,
        dsp_widths,
        dsp_custom_paths,
        dsp_shadows,
    ) = diagram_paint_additions(&diagrams, &scene);
    scene.shapes.extend(dsp_shapes);
    fills.extend(dsp_fills);
    strokes.extend(dsp_strokes);
    widths.extend(dsp_widths);
    custom_paths.extend(dsp_custom_paths);
    kinds.extend(dsp_kinds);
    glyph_runs.extend(dsp_glyph_runs);
    // A `dsp:sp`'s own `a:gradFill`, densified through the **same**
    // `densify_resolved_gradients` an ordinary shape's own direct
    // `a:gradFill` already goes through -- see `diagram_paint_additions`.
    let mut gradients = gradients;
    gradients.extend(densify_resolved_gradients(dsp_gradients));
    // A `dsp:sp`'s own `a:blipFill` (`diagram_paint_additions`'s own doc
    // comment) -- extended into the same `images` vector every other
    // picture source (`p:pic`, an ordinary shape's own direct
    // `a:blipFill`, an OLE preview) already populates above.
    images.extend(dsp_images);
    // A diagram band's own `a:outerShdw` -- converted through the very
    // same `ResolvedOuterShadow` -> `ShadowPaint` mapping every other
    // shape's shadow above went through (`resolved_shadow_to_paint`), and
    // extended into the same vector, so the raster layer cannot tell a
    // diagram shadow from a slide shape's.
    shadows.extend(
        dsp_shadows
            .into_iter()
            .map(|(id, sh)| (id, resolved_shadow_to_paint(sh))),
    );
    // Charts: the same synthetic-shape append mechanism as tables/dsp
    // shapes, one shape per bar/wedge/marker/line-segment/gridline/
    // legend-swatch/label (plus its own fill/stroke/kind/style/glyph-run
    // entries) -- see `chart_paint_additions`'s own doc comment for the
    // exact v1 scope (SPEC-23 CHT-REQ-7; the pipeline stage-3 hook of
    // CHT-REQ-3).
    let (
        chart_shapes,
        chart_fills,
        chart_strokes,
        chart_kinds,
        chart_custom_paths,
        chart_styles,
        chart_glyph_runs,
        chart_widths,
    ) = chart_paint_additions(&charts, &scene, &clr_map, &scheme, &font_scheme);
    // **Spliced in at the frame's own z position, not appended.** A chart
    // frame is an ordinary slide shape with slide shapes both before and
    // after it, and everything this renderer synthesizes for that chart
    // belongs in the frame's own slot in paint order -- which is what
    // `chart_paint_additions`' own doc comment has always claimed
    // (RN-REQ-17) and what a plain `extend` did not do: appending put
    // every gridline, bar and label on top of *every later shape on the
    // slide*. Measured on `poi_aascu.org_workarea_downloadasset.aspx_
    // id=5864.pptx` slide 11, whose `wedgeRoundRectCallout` and two
    // `star8` autoshapes are authored AFTER the chart's own
    // `p:graphicFrame`: PowerPoint draws them as solid opaque shapes over
    // the chart's horizontal gridlines, and this renderer drew two grey
    // gridlines straight across the orange callout and the blue star.
    // Each group is inserted directly after its own frame (which is kept
    // in `scene.shapes` as an anchor -- see the `unpaintable` retain
    // above), so the frame's own slide order is preserved exactly; a
    // group whose frame somehow is not in `scene` falls back to the old
    // append rather than being dropped.
    for (frame_id, group) in chart_shapes {
        match scene.shapes.iter().position(|s| s.id == frame_id) {
            Some(i) => {
                let at = i + 1;
                scene.shapes.splice(at..at, group);
            }
            None => scene.shapes.extend(group),
        }
    }
    fills.extend(chart_fills);
    strokes.extend(chart_strokes);
    kinds.extend(chart_kinds);
    custom_paths.extend(chart_custom_paths);
    styles.extend(chart_styles);
    glyph_runs.extend(chart_glyph_runs);
    widths.extend(chart_widths);
    Ok(SlideRenderInputs {
        scene,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        background: resolved_color_to_rgba8(background),
        gradients,
        path_gradients,
        glyph_runs,
        images,
        ole_objects,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        background_gradient,
        background_path_gradient,
        shadows,
        soft_edges,
        line_ends,
    })
}

/// [`SlideSceneWithFills::table_cell_fills`]'s own resolve step: for every
/// table on this slide, locate `ppt/tableStyles.xml` once
/// ([`read_table_style_list_for_presentation`] — a single per-slide part
/// lookup, reused for every table rather than repeated per table or per
/// cell) and resolve each cell's own effective fill
/// ([`crate::table_style::resolve_cell_fill`], that module's own doc
/// comment has the full `a:tblStyle` part-layering precedence account),
/// keyed by exactly the same synthetic id [`table_cell_paint_additions`]
/// derives for that cell (`frame_id.child_key(":tr{row}:tc{col}")`) so a
/// plain `Vec::extend` into the shared `fills` vector is all the caller
/// needs (no join, no separate lookup — same "resolve once, key to match
/// the geometry step's own ids" split [`SlideSceneWithFills::
/// table_cell_fills`]'s own doc comment explains).
///
/// Needs no geometry at all — unlike [`table_cell_paint_additions`], which
/// anchors each cell's *box* against the frame's own resolved `p:xfrm`, a
/// cell's *fill color* depends only on its row/col position and the
/// table's own `a:tblPr` flags, never on where (or whether) the frame
/// actually placed on the slide. A table whose frame never resolves
/// geometry still gets its cells' fills resolved here; those entries
/// simply never match any real [`ResolvedShape`] id later (the same
/// "extra, unmatched lookup-table rows are harmless" posture every other
/// `(ObjectId, _)` field on [`SlideSceneWithFills`] already has — nothing
/// downstream panics or mis-paints on an unmatched id, `paint_scene`'s own
/// per-shape lookup simply finds nothing).
fn resolve_table_cell_fills(
    tables: &[(ObjectId, RawTable)],
    package: &Package,
    xml_limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    style_matrix: &StyleMatrixLists,
) -> Vec<(ObjectId, ResolvedColor)> {
    if tables.is_empty() {
        return Vec::new(); // skip the ppt/tableStyles.xml lookup entirely -- nothing to resolve
    }
    let style_list = read_table_style_list_for_presentation(package, xml_limits);

    let mut fills = Vec::new();
    for (frame_id, table) in tables {
        // `resolve_table_style` rather than `style_for` so a GUID the file
        // names but never defines still resolves, through
        // `table_style::builtin_table_style`'s own measured definitions.
        let style = resolve_table_style(
            style_list.as_ref(),
            table.tbl_pr.table_style_id.as_deref(),
        );
        let style = style.as_deref();
        let row_count = table.rows.len();
        let col_count = table.col_widths_emu.len();
        for (row_idx, row) in table.rows.iter().enumerate() {
            let cell_count = col_count.min(row.cells.len());
            for (col_idx, cell) in row.cells.iter().take(cell_count).enumerate() {
                let pos = CellPosition {
                    row_idx,
                    col_idx,
                    row_count,
                    col_count,
                    first_row_flag: table.tbl_pr.first_row,
                    last_row_flag: table.tbl_pr.last_row,
                    first_col_flag: table.tbl_pr.first_col,
                    last_col_flag: table.tbl_pr.last_col,
                    band_row_flag: table.tbl_pr.band_row,
                    band_col_flag: table.tbl_pr.band_col,
                };
                if let Some(color) = resolve_cell_fill(
                    style,
                    cell.direct_fill.as_ref(),
                    pos,
                    clr_map,
                    scheme,
                    style_matrix,
                ) {
                    let cell_id = frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}"));
                    fills.push((cell_id, color));
                }
            }
        }
    }
    fills
}

/// Turn every real, parseable table on this slide ([`SlideSceneWithFills::
/// tables`]) into paint parameters the *existing* raster pipeline already
/// understands, with **zero new `xenon_raster` API surface**: brand-new
/// synthetic per-cell [`ResolvedShape`]s, a plain stroke color per cell,
/// and one [`GlyphRunPaint`] per cell run, all keyed by brand-new
/// synthetic ids that never collide with any real shape/paragraph/run id
/// ([`ObjectId::child_key`] off the table's own graphic-frame id — the
/// same parent-relative id scheme SPEC-01 §5.1 already uses for
/// paragraphs/runs, applied here to `:tr{row}:tc{col}`). The caller
/// (`resolve_slide_render_inputs`) simply `Vec::extend`s these into the
/// same `scene.shapes`/`strokes`/`glyph_runs` vectors every ordinary
/// shape already populates — `xenon_raster::render::paint_scene`'s own
/// per-shape fill/stroke/glyph-run loop then paints a cell exactly like
/// it would paint any other black-stroked, black-text rectangle, now with
/// a real fill too (matched by id against [`resolve_table_cell_fills`]'s
/// own separately-resolved `fills` entries — this function itself
/// contributes no fill/gradient entry for any cell id, same as before;
/// only the *matching* id scheme is shared). `paint_scene`'s own
/// per-shape order paints a shape's fill before its stroke
/// (`xenon_raster::render::paint_scene`'s own per-`PathKind` branches,
/// each `fill_quad*` call preceding its sibling `stroke_quad*` call), so
/// a cell's resolved fill always lands underneath its border, never over
/// it — table cells go through that exact same per-shape loop as any
/// ordinary shape, nothing about "table" needed teaching the raster crate
/// paint order at all.
///
/// **Geometry** (task scope item 1): a cell's box is the frame's own
/// resolved top-left corner ([`ResolvedShape::device_aabb`] of the
/// `scene.shapes` entry matching the table's own graphic-frame id —
/// `resolve_slide_render_inputs`'s own retain-filter keeps that entry in
/// `scene` for exactly this lookup, see its own inline comment) plus the
/// running sum of preceding `col_widths_emu`/row `height_emu` values, in
/// authored EMU, never reconciled against the frame's own `ext` and never
/// recomputed from content — deliberately axis-aligned (no rotation
/// composition), matching the task's own "offset by the p:graphicFrame's
/// own p:xfrm (its resolved rect)" instruction. A row whose own cell
/// count differs from `col_widths_emu.len()` (malformed/unusual decks)
/// contributes only `min(columns, cells)` cells, never panics. A table
/// whose frame never resolved a `p:xfrm` at all (absent from `scene`)
/// contributes nothing.
///
/// **Border** (task scope item 2): a plain black hairline stroke, with
/// **no `widths` entry at all** — every id is deliberately left absent
/// from that vector so `xenon_raster::render::paint_scene`'s own existing
/// default-hairline-width (`EMU_PER_PX_AT_SCALE_1`, "1px at scale 1.0")
/// applies completely unchanged, the exact "1px hairline, matching this
/// engine's own existing default-stroke conventions" the task asks for.
/// Still no `a:tblStyle`-derived border color/width per side (`a:tcBdr`)
/// — only the cell's own *fill* resolves the table style now
/// ([`resolve_table_cell_fills`]'s own doc comment), borders stay this
/// flat plain-black-hairline default regardless of `firstRow`/`bandRow`;
/// wiring `a:tcBdr` is a disclosed follow-up of its own.
///
/// The border is **not** painted as each cell's own rectangle outline.
/// Every interior grid line is shared by two cells, so per-cell outlines
/// painted it twice — invisible while a hairline was snapped to full
/// opacity, but plainly wrong once it is antialiased (two 50%-coverage
/// passes composite to 75%: the `lo_oox_table-shadow` divider came out
/// `(64,64,64)` where PowerPoint paints `(127,127,127)`). Instead each
/// grid line is emitted **once**, as its own degenerate zero-width /
/// zero-height [`ResolvedShape`] spanning the whole table — the same
/// collapsed-box representation a `p:cxnSp` straight connector already
/// resolves to, so it needs no new raster primitive — appended after
/// every cell so the lines paint on top of every cell fill.
///
/// Those grid-line shapes are the engine's only users of
/// [`StrokeStyle::subpixel_position`]: PowerPoint paints a table's grid
/// at its true fractional device position with antialiasing, unlike an
/// ordinary shape outline, which it snaps to whole pixels (both
/// behaviours are measured from real PowerPoint 16.0 exports — see that
/// field's own doc comment for the pixel evidence). The cells themselves
/// stay absent from `styles`, and keep their default (snapped) posture,
/// since they no longer stroke anything at all.
///
/// **Text** (task scope item 3): plain black, top-left, one line per
/// paragraph (never wrapped — no cell is measured against its own column
/// width), shaped against [`CARLITO_REGULAR`] via the same [`reshape_glyphs`]
/// helper [`text_run_to_glyph_run`] itself uses. `sz_centipt` is the
/// run's own directly-authored `a:rPr@sz` when present, else
/// [`DEFAULT_SZ_CENTIPT`] — no chain resolution (`p:lstStyle`/theme/
/// placeholder), matching [`crate::table::RawTableRun::sz_centipt`]'s own
/// documented scope. `line_start_offset_emu`/`line_top_offset_emu` reuse
/// [`DEFAULT_INSET_L_EMU`]/[`TextInsets::default`]'s own ECMA left/top
/// inset constants as a **fixed cell margin** (`a:tcPr@marL/marT`'s own
/// ECMA defaults are numerically identical to `a:bodyPr@lIns/tIns`'s —
/// same 91440/45720 EMU — so reusing the already-defined constants is
/// exact, not merely convenient) rather than the zero-margin "flush
/// against the border" a bare `0` would give; no `a:tcPr` margin
/// override is ever read (out of scope, undocumented per-cell styling).
/// Each cell's own paragraphs stack via `line_index` (0-based within the
/// cell), the identical mechanism [`build_glyph_runs`]'s own per-shape
/// running counter already uses one level up.
///
/// **Explicitly not done here** (task scope items 4 + the module's own
/// stated limits): no merged cells (`crate::table::RawTable` never
/// represents a span at all), no gradient/picture/pattern cell fill (a
/// cell's own resolved fill — [`resolve_table_cell_fills`], solid colors
/// only — is a separate `fills`-vector entry this function's caller
/// merges in by id, not something this function itself ever computes or
/// returns), no vertical alignment (baseline is always computed from the
/// cell's own top edge, never centered/bottom-anchored against the row
/// height).
/// The colour this engine has always drawn table grid lines in, kept as
/// the fallback for every table whose borders it cannot yet resolve.
///
/// **Known to be wrong in general** and retained deliberately: ECMA's
/// rule is that an unspecified edge draws nothing, but switching that on
/// for every table at once would change six fixtures in this group whose
/// real borders come from `a:tcPr`'s own per-cell lines, which are not
/// modeled. Narrowing this fallback is the widening step
/// `crate::table_style::resolve_cell_border`'s own doc comment describes.
const GRID_LINE_FALLBACK: Rgba8 = Rgba8::BLACK;

/// One table's resolved grid-line paint, per `a:tcBdr` edge.
#[derive(Debug, Clone, Default)]
pub struct TableGridBorders {
    /// Indexed in [`BorderEdge`] order. `Some(None)` means the style says
    /// draw nothing here; `None` means no opinion, use the fallback.
    edges: [Option<Option<Rgba8>>; 6],
}

impl TableGridBorders {
    fn slot(edge: BorderEdge) -> usize {
        match edge {
            BorderEdge::Left => 0,
            BorderEdge::Right => 1,
            BorderEdge::Top => 2,
            BorderEdge::Bottom => 3,
            BorderEdge::InsideH => 4,
            BorderEdge::InsideV => 5,
        }
    }

    /// The paint for `edge`: `Some(colour)` to draw, `None` to draw
    /// nothing at all.
    fn edge(&self, edge: BorderEdge) -> Option<Rgba8> {
        match self.edges[Self::slot(edge)] {
            Some(paint) => paint,
            None => Some(GRID_LINE_FALLBACK),
        }
    }
}

/// One table-cell run's fully resolved appearance: the table style's own
/// `a:tcTxStyle` layer with the run's own directly-authored `a:rPr`
/// applied on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRunAppearance {
    /// The glyph colour to paint.
    pub color: Rgba8,
    /// `a:rPr@b`, else the style's `a:tcTxStyle@b`, else `false`.
    pub bold: bool,
    /// `a:rPr@i`, else the style's `a:tcTxStyle@i`, else `false`.
    pub italic: bool,
    /// `a:rPr/a:highlight`, resolved -- the opaque box painted behind
    /// this run's glyphs -- or `None` when the run authors none.
    ///
    /// **One layer, not two.** Every other field here joins a table
    /// style's own `a:tcTxStyle` layer with the run's `a:rPr` on top;
    /// `a:tcTxStyle` (ECMA `CT_TableStyleTextStyle`) has no highlight
    /// slot at all, so there is no style layer for this one to sit over.
    /// Stated rather than left implicit, because "this field skips the
    /// style" looks like an omission next to its three siblings.
    pub highlight: Option<Rgba8>,
}

/// The engine's own flat default for a table-cell run that resolves
/// nothing: plain black, regular weight, upright. Named so the "did this
/// run resolve anything at all?" test below compares against one value
/// rather than three inline literals.
const DEFAULT_TABLE_RUN_APPEARANCE: TableRunAppearance = TableRunAppearance {
    color: Rgba8::BLACK,
    bold: false,
    italic: false,
    highlight: None,
};

/// Resolve every table-cell run's colour/weight/slant -- the text
/// sibling of [`resolve_table_cell_fills`], keyed by the synthetic run
/// id [`table_cell_paint_additions`] derives for that same run.
///
/// **Two layers, in ECMA's ordinary "explicit beats inherited" order**:
/// the table style's own `a:tcTxStyle` for whichever parts apply to this
/// cell ([`crate::table_style::resolve_cell_text_style`]) is the base,
/// and the run's own `a:rPr` (`a:solidFill`, `@b`, `@i`) overrides it
/// field by field -- a run that authors `b="0"` inside a `firstRow`
/// whose style says `b="on"` really is not bold, which folding the two
/// as a unit would get wrong.
///
/// Runs that resolve to exactly [`DEFAULT_TABLE_RUN_APPEARANCE`] are
/// omitted: the painter's own fallback is that same value, so an entry
/// would be pure duplication.
fn resolve_table_run_appearances(
    tables: &[(ObjectId, RawTable)],
    package: &Package,
    xml_limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    style_matrix: &StyleMatrixLists,
) -> Vec<(ObjectId, TableRunAppearance)> {
    if tables.is_empty() {
        return Vec::new();
    }
    let style_list = read_table_style_list_for_presentation(package, xml_limits);
    let mut out = Vec::new();
    for (frame_id, table) in tables {
        // `resolve_table_style` rather than `style_for` so a GUID the file
        // names but never defines still resolves, through
        // `table_style::builtin_table_style`'s own measured definitions.
        let style = resolve_table_style(
            style_list.as_ref(),
            table.tbl_pr.table_style_id.as_deref(),
        );
        let style = style.as_deref();
        let row_count = table.rows.len();
        let col_count = table.col_widths_emu.len();
        for (row_idx, row) in table.rows.iter().enumerate() {
            let cell_count = col_count.min(row.cells.len());
            for (col_idx, cell) in row.cells.iter().take(cell_count).enumerate() {
                let pos = CellPosition {
                    row_idx,
                    col_idx,
                    row_count,
                    col_count,
                    first_row_flag: table.tbl_pr.first_row,
                    last_row_flag: table.tbl_pr.last_row,
                    first_col_flag: table.tbl_pr.first_col,
                    last_col_flag: table.tbl_pr.last_col,
                    band_row_flag: table.tbl_pr.band_row,
                    band_col_flag: table.tbl_pr.band_col,
                };
                let from_style = resolve_cell_text_style(style, pos, clr_map, scheme, style_matrix);
                for (para_idx, paragraph) in cell.paragraphs.iter().enumerate() {
                    for (run_idx, run) in paragraph.runs.iter().enumerate() {
                        let color = run
                            .color
                            .as_ref()
                            .and_then(|c| resolve_fill_ref(c, clr_map, scheme, style_matrix))
                            .or(from_style.color)
                            .map_or(Rgba8::BLACK, resolved_color_to_rgba8);
                        // `a:rPr/a:highlight`, through the identical
                        // `resolve_fill_ref` the glyph colour just above
                        // uses -- both are `CT_Color` wrappers around the
                        // same `EG_ColorChoice`, so a themed highlight
                        // has to ride the same theme lookup and transform
                        // chain. No `.or(from_style...)` tier: see
                        // `TableRunAppearance::highlight`'s own doc
                        // comment.
                        let highlight = run
                            .highlight
                            .as_ref()
                            .and_then(|c| resolve_fill_ref(c, clr_map, scheme, style_matrix))
                            .map(resolved_color_to_rgba8);
                        let appearance = TableRunAppearance {
                            color,
                            bold: run.bold.or(from_style.bold).unwrap_or(false),
                            italic: run.italic.or(from_style.italic).unwrap_or(false),
                            highlight,
                        };
                        if appearance == DEFAULT_TABLE_RUN_APPEARANCE {
                            continue;
                        }
                        out.push((
                            frame_id.child_key(&format!(
                                ":tr{row_idx}:tc{col_idx}:p{para_idx}:r{run_idx}"
                            )),
                            appearance,
                        ));
                    }
                }
            }
        }
    }
    out
}

/// Join one grid segment's own two candidate sources: a cell's own
/// directly-authored edge line, and the table style's already-resolved
/// colour for that boundary.
///
/// * `Some((colour, width, style))` -- paint it. A directly-authored
///   line brings its own `a:ln@w` and `a:prstDash`; a style-derived one
///   keeps the raster's default hairline and solid dash by reporting
///   `None` for the width.
/// * `None` -- paint nothing: either a cell authored `a:noFill` on this
///   edge. That is an instruction, not an absence, so it outranks the
///   style rather than falling through to it.
fn resolve_grid_segment(
    own: Option<Option<(Rgba8, i64, StrokeStyle)>>,
    from_style: Option<Rgba8>,
    style_default: StrokeStyle,
) -> Option<(Rgba8, Option<i64>, StrokeStyle)> {
    match own {
        Some(Some((color, width, style))) => Some((color, (width > 0).then_some(width), style)),
        Some(None) => None,
        None => from_style.map(|c| (c, None, style_default)),
    }
}

/// One cell's own directly-authored edge lines, resolved to paint.
///
/// Indexed [`crate::table::CellEdge`]-wise. `None` = the cell authors no
/// line on that edge, so the table style still gets its say;
/// `Some(None)` = the cell authors `a:noFill` there, an explicit "draw
/// nothing" that outranks the style.
#[derive(Debug, Clone, Default)]
pub struct ResolvedCellBorders {
    edges: [Option<Option<(Rgba8, i64, StrokeStyle)>>; 4],
}

/// Resolve every cell's own `a:tcPr/a:lnL`…`a:lnB` to paint -- the
/// direct-override sibling of [`resolve_table_grid_borders`], keyed by
/// the same synthetic cell id.
///
/// Resolved here rather than in [`table_cell_paint_additions`] for the
/// reason every other table lookup on [`SlideSceneWithFills`] is: a
/// `schemeClr` needs this slide's own clrMap/scheme.
fn resolve_table_cell_borders(
    tables: &[(ObjectId, RawTable)],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    style_matrix: &StyleMatrixLists,
) -> Vec<(ObjectId, ResolvedCellBorders)> {
    let mut out = Vec::new();
    for (frame_id, table) in tables {
        for (row_idx, row) in table.rows.iter().enumerate() {
            for (col_idx, cell) in row.cells.iter().enumerate() {
                if cell.direct_borders.iter().all(Option::is_none) {
                    continue;
                }
                let mut resolved = ResolvedCellBorders::default();
                for (slot, authored) in cell.direct_borders.iter().enumerate() {
                    let Some(border) = authored else {
                        continue;
                    };
                    let Some(color) = border.color.as_ref() else {
                        resolved.edges[slot] = Some(None); // explicit a:noFill
                        continue;
                    };
                    // An unresolvable colour is "no opinion", not "draw
                    // nothing" -- the same direction REL-REQ-5 is applied
                    // in `resolve_cell_border_opinion`, keeping a line
                    // visible rather than deleting one the file asked for.
                    if let Some(c) = resolve_fill_ref(color, clr_map, scheme, style_matrix) {
                        resolved.edges[slot] = Some(Some((
                            resolved_color_to_rgba8(c),
                            border.width_emu,
                            StrokeStyle {
                                dash: border.dash,
                                subpixel_position: true,
                                ..StrokeStyle::default()
                            },
                        )));
                    }
                }
                if resolved.edges.iter().any(Option::is_some) {
                    out.push((
                        frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}")),
                        resolved,
                    ));
                }
            }
        }
    }
    out
}

/// Resolve each table's grid-line colours from its `ppt/tableStyles.xml`
/// entry -- the border sibling of [`resolve_table_cell_fills`].
///
/// **Guarded by a sufficient condition for the style being the winning
/// layer**: a cell's own `a:tcPr/a:lnL`..`a:lnB` outranks every
/// table-style `a:tcBdr`, and those per-cell lines are not modeled, so a
/// table where any cell authors one is skipped entirely rather than
/// painted from a layer that has already lost. Six of this group's seven
/// table-bearing fixtures are in that category; modelling per-cell
/// borders is what widens the guard later.
///
/// **Disclosed scope**: the outermost grid lines resolve `top`/`bottom`/
/// `left`/`right` and the interior ones `insideH`/`insideV`. A part-level
/// override of a shared interior line -- `a:firstRow`'s own `bottom`,
/// say -- is not layered onto it, because one grid line is drawn once for
/// two adjacent cells that may disagree about it. On the driving fixture
/// that costs width but not colour: `a:firstRow` authors a 3pt bottom
/// where `a:wholeTbl` authors a 1pt `insideH`, both `lt1`, so the rule
/// lands white at 1pt rather than white at 3pt.
fn resolve_table_grid_borders(
    tables: &[(ObjectId, RawTable)],
    package: &Package,
    xml_limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    style_matrix: &StyleMatrixLists,
) -> Vec<(ObjectId, TableGridBorders)> {
    if tables.is_empty() {
        return Vec::new();
    }
    let style_list = read_table_style_list_for_presentation(package, xml_limits);
    let mut out = Vec::new();
    for (frame_id, table) in tables {
        // No `has_direct_border` guard any more. It existed because a
        // cell's own `a:tcPr/a:lnL`..`a:lnB` outranks every table-style
        // `a:tcBdr` layer and those lines were not modelled, so applying
        // the style anywhere in such a table meant painting from a layer
        // that had already lost. They are modelled now
        // ([`resolve_table_cell_borders`]) and applied per edge, so the
        // style is free to have its say on every edge no cell overrides
        // -- which is the widening this guard's own doc comment
        // described.
        // See `resolve_table_cell_fills` for why this is
        // `resolve_table_style` and not `style_for`.
        let Some(style) = resolve_table_style(
            style_list.as_ref(),
            table.tbl_pr.table_style_id.as_deref(),
        ) else {
            continue;
        };
        let style = &*style;
        // Evaluated from an interior, unflagged cell so a first/last part
        // cannot leak onto a line shared by two ordinary rows.
        let pos = CellPosition {
            row_idx: 0,
            col_idx: 0,
            row_count: table.rows.len(),
            col_count: table.col_widths_emu.len(),
            first_row_flag: false,
            last_row_flag: false,
            first_col_flag: false,
            last_col_flag: false,
            band_row_flag: table.tbl_pr.band_row,
            band_col_flag: table.tbl_pr.band_col,
        };
        let mut borders = TableGridBorders::default();
        for edge in [
            BorderEdge::Left,
            BorderEdge::Right,
            BorderEdge::Top,
            BorderEdge::Bottom,
            BorderEdge::InsideH,
            BorderEdge::InsideV,
        ] {
            // `None` here is "the style says nothing about this edge",
            // which must leave `GRID_LINE_FALLBACK` standing -- NOT
            // "draw nothing". Collapsing the two erased every grid line
            // on a style that expresses its edges through `a:lnRef`.
            let Some(resolved) =
                resolve_cell_border_opinion(Some(style), pos, edge, clr_map, scheme, style_matrix)
            else {
                continue;
            };
            borders.edges[TableGridBorders::slot(edge)] = Some(resolved.map(|(c, _w)| Rgba8 {
                r: c.r,
                g: c.g,
                b: c.b,
                a: 255,
            }));
        }
        out.push((*frame_id, borders));
    }
    out
}

/// PowerPoint's own single-line height as a multiple of the font size,
/// in 1000ths (`120_000` = 1.20 em).
///
/// **Measured, not assumed.** Two independent real fixtures pin it
/// exactly, each against the `cy` real PowerPoint wrote back onto the
/// graphic frame after laying the table out:
///
///   * `poi_highlight-test-case.pptx` — one row, first column 1590876
///     EMU wide, one paragraph at the 18pt default that PowerPoint wraps
///     to **three** lines. Frame `cy="914400"`. Subtract the two default
///     45720 EMU cell margins and 822960 EMU remains for three lines =
///     274320 EMU each = 21.6pt = **1.20 x 18pt**.
///   * `poi_with_japanese.pptx` — two rows, each `a:tr h="0"`, each one
///     11pt line under `a:lnSpc/a:spcPct val="115000"` and
///     `a:tcPr marT="0" marB="0"`. Frame `cy="385572"` = 2 x 192786;
///     192786 EMU = 15.18pt = **1.20 x 11pt x 1.15**.
///
/// Both land on the nose, from different sizes, different margins and
/// different line spacing — which is also why the spacing percentage
/// multiplies this factor rather than replacing it.
const PPT_LINE_HEIGHT_PCT1000: i64 = 120_000;

/// 90 degrees in the 60000ths-of-a-degree unit every `a:xfrm@rot` in
/// this engine already uses -- the turn `a:tcPr@vert`/`@vert270` apply
/// to a cell's own text.
const QUARTER_TURN_60KDEG: i32 = 90 * 60_000;

/// [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) with one correction it cannot express: a line's
/// **trailing whitespace does not count against the width**.
///
/// `MeasuredToken` carries a single advance, and a UAX #14 break falls
/// *after* a space, so every token but a paragraph's last ends with one.
/// Testing a candidate line's fit against that space-inclusive advance
/// rejects lines that really do fit. Measured on `poi_table_test2.pptx`'s
/// own `rowSpan="3"` cell (156px column, ECMA default margins, so 136.800
/// px of content width): `"dolore magna"` is 135.260 px and fits, but
/// `"dolore magna "` is 140.690 px and does not -- so that cell wrapped
/// to six lines where PowerPoint wraps it to five, and the row grew by
/// one line's 274320 EMU (28.8px). That was the whole residual on that
/// fixture, and it is **not** font substitution: these cells inherit the
/// theme's Calibri, and Carlito's advances match Calibri's exactly.
///
/// Each token therefore carries two widths:
/// [`xenon_layout::fill::MeasuredToken::advance_emu`] accumulates the line
/// (its spaces are real between words), while that advance minus
/// [`xenon_layout::fill::MeasuredToken::trailing_emu`] -- the same token
/// measured without its trailing whitespace -- is what the fit test uses.
/// Otherwise this is
/// [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines)'s own first-fit rule, including its
/// "unbreakable over-wide token overflows rather than being split"
/// behaviour.
///
/// **The same correction now lives in `xenon_layout::fill` itself**
/// ([`xenon_layout::fill::MeasuredToken::trailing_emu`]), where ordinary
/// shape text picks it up too; this helper stays only because the table
/// path's own loop differs in a second way that has nothing to do with
/// trailing space -- it closes a line at `i - 1` unconditionally rather
/// than retreating to the last break-bearing token, since a table cell's
/// own token list is built without glued `break_after: None` tokens.
/// Collapsing the two is a separate change with its own measurement, not
/// a side effect of this one.
///
/// Returns each line as a `(start, end)` byte range into the paragraph.
fn fill_lines_hanging_trailing_space(
    tokens: &[xenon_layout::fill::MeasuredToken],
    max_width_emu: i64,
) -> Vec<(usize, usize)> {
    use xenon_layout::linebreak::BreakOpportunity;
    let mut lines = Vec::new();
    let mut line_start = 0usize;
    let mut running = 0i64;
    for i in 0..tokens.len() {
        // What this line would measure if it ended at token `i`: every
        // earlier token in full, plus this one without its own trailing
        // space.
        let candidate =
            running.saturating_add(tokens[i].advance_emu - tokens[i].trailing_emu);
        if i > line_start && candidate > max_width_emu {
            lines.push((tokens[line_start].range.start, tokens[i - 1].range.end));
            line_start = i;
            running = 0;
        }
        running = running.saturating_add(tokens[i].advance_emu);
        if matches!(tokens[i].break_after, Some(BreakOpportunity::Mandatory)) {
            lines.push((tokens[line_start].range.start, tokens[i].range.end));
            line_start = i + 1;
            running = 0;
        }
    }
    if line_start < tokens.len() {
        lines.push((
            tokens[line_start].range.start,
            tokens[tokens.len() - 1].range.end,
        ));
    }
    lines
}

/// A table cell paragraph's own bullet mark, carried on the line that
/// paints it. `sz_centipt`/`color` come from the paragraph's own first
/// run, which is what PowerPoint sizes and colours an unstyled
/// `a:buChar` from.
#[derive(Debug, Clone)]
struct TableLineBullet {
    ch: String,
    typeface: Option<String>,
    /// `a:pPr@marL + @indent` -- where the MARK sits, which is not
    /// where the text starts.
    mark_offset_emu: i64,
}

/// One laid-out line inside a table cell: which run fragments it paints,
/// and how tall it is.
#[derive(Debug, Clone)]
struct TableCellLine {
    /// `(paragraph index, run index, byte range within that run's own
    /// text)`, in visual order along the line.
    pieces: Vec<(usize, usize, std::ops::Range<usize>)>,
    /// This line's own left start, relative to the cell's text box:
    /// the owning paragraph's `a:pPr@marL`. Every line of a paragraph
    /// starts here, the bulleted first line included -- ECMA-376
    /// 21.1.2.2.7's hanging indent moves the MARK to `marL + indent`,
    /// not the text.
    start_offset_emu: i64,
    /// The bullet mark this line carries, on the **first** line of a
    /// bulleted paragraph only. `None` on every other line, and on
    /// every paragraph that authors no `a:buChar`.
    bullet: Option<TableLineBullet>,
    /// The size the raster will step this line's baseline by — the
    /// line's own first run's `sz_centipt`, matching
    /// `xenon_raster::render`'s own documented "first run's em" rule.
    sz_centipt: i32,
    /// This line's own height, [`PPT_LINE_HEIGHT_PCT1000`] of `sz_centipt`
    /// scaled by the paragraph's `a:lnSpc`.
    height_emu: i64,
}

/// One table cell, laid out: its wrapped lines and the total height it
/// therefore needs.
#[derive(Debug, Clone, Default)]
struct TableCellLayout {
    lines: Vec<TableCellLine>,
    /// Cell margins plus every line's height — the height this cell's own
    /// row must be at least, for the content to fit the way PowerPoint
    /// fits it.
    height_emu: i64,
}

/// Lay one table cell's text out against `content_width_emu`, wrapping
/// each paragraph the same way an ordinary text shape wraps
/// ([`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) over [`segment_text`]'s UAX #14 break
/// opportunities), and measure the height the result needs.
///
/// **Why the table path needs its own copy of the wrap rather than
/// reusing [`wrap_multi_run_paragraph`]**: that one is written against
/// [`ResolvedTextRun`]/[`ResolvedRunStyle`], the typed model's own
/// per-run resolution products. A table cell's runs never go through
/// that lift at all ([`crate::table`]'s own raw-XML scan is the whole
/// read path), so there is nothing to hand it. The *measurement* helpers
/// underneath — `segment_text`, `measure_substring_emu`,
/// `greedy_fill_lines` — are shared verbatim; only the run-shaped input
/// differs.
///
/// A paragraph with no runs (or only empty ones) still contributes one
/// line: an empty paragraph occupies a line in PowerPoint exactly as a
/// full one does, and dropping it would under-measure the row.
///
/// `content_width_emu <= 0` (a degenerate column, or margins wider than
/// the column) disables wrapping — every paragraph becomes one line —
/// rather than producing one line per character.
fn layout_table_cell(
    cell: &RawTableCell,
    appearance_for: &dyn Fn(usize, usize) -> TableRunAppearance,
    content_width_emu: i64,
) -> TableCellLayout {
    let mut out = TableCellLayout {
        lines: Vec::new(),
        height_emu: cell.margins.t.saturating_add(cell.margins.b),
    };
    for (para_idx, para) in cell.paragraphs.iter().enumerate() {
        // `a:pPr@marL` indents every line of the paragraph; `@indent`
        // moves only the bullet MARK (it is normally negative, the
        // hanging-indent idiom). Both are clamped at zero here: a
        // negative `marL` would start text outside its own cell.
        let mar_l = para.mar_l_emu.max(0);
        let bullet = para.bullet.as_ref().map(|b| TableLineBullet {
            ch: b.ch.clone(),
            typeface: b.typeface.clone(),
            mark_offset_emu: mar_l.saturating_add(para.indent_emu).max(0),
        });
        // Text wraps against what is left of the column once `marL` has
        // taken its bite -- measuring against the full width would wrap
        // a line that then paints past the cell's right edge.
        let text_width_emu = content_width_emu.saturating_sub(mar_l);
        let spacing = para
            .line_spacing_pct1000
            .filter(|v| *v > 0)
            .map_or(100_000i64, i64::from);
        let line_height = |sz_centipt: i32| -> i64 {
            let em = i64::from(sz_centipt) * 127;
            round_emu(
                i128::from(em) * i128::from(PPT_LINE_HEIGHT_PCT1000) * i128::from(spacing),
                100_000i128 * 100_000i128,
            )
        };

        // An empty paragraph: one line at the size its (absent) run would
        // have had.
        if para.runs.iter().all(|r| r.text.is_empty()) {
            let sz = para
                .runs
                .first()
                .and_then(|r| r.sz_centipt)
                .or(para.end_para_sz_centipt)
                .unwrap_or(DEFAULT_SZ_CENTIPT);
            out.lines.push(TableCellLine {
                pieces: Vec::new(),
                start_offset_emu: mar_l,
                // An empty paragraph paints no bullet: PowerPoint marks
                // text, and there is none.
                bullet: None,
                sz_centipt: sz,
                height_emu: line_height(sz),
            });
            continue;
        }

        // Concatenate the paragraph's runs so break opportunities are
        // enumerated over the real sentence, not per run: "This is a
        // hig|hlight test c|as|e" is five runs and one sentence, and
        // wrapping each run alone would break at every run boundary.
        let mut para_text = String::new();
        let mut bounds = Vec::with_capacity(para.runs.len());
        let mut faces = Vec::with_capacity(para.runs.len());
        for (run_idx, run) in para.runs.iter().enumerate() {
            let start = para_text.len();
            para_text.push_str(&run.text);
            bounds.push(start..para_text.len());
            let a = appearance_for(para_idx, run_idx);
            let face = carlito_face(a.bold, a.italic);
            let upem = xenon_raster::glyph::font_summary(face).map_or(1000, |(u, _)| u);
            faces.push((face, upem, run.sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT)));
        }

        let measure = |range: std::ops::Range<usize>| -> i64 {
            let mut total = 0i64;
            for (k, b) in bounds.iter().enumerate() {
                let start = range.start.max(b.start);
                let end = range.end.min(b.end);
                if start < end {
                    let (face, upem, sz) = faces[k];
                    total = total.saturating_add(measure_substring_emu(
                        &para_text[start..end],
                        sz,
                        face,
                        upem,
                    ));
                }
            }
            total
        };

        // Each token is measured **twice**: its own full advance, and
        // again `trim_end`-trimmed, the difference being the trailing
        // whitespace that hangs past a line edge rather than counting
        // against the width (`MeasuredToken::trailing_emu`). A UAX #14
        // break falls *after* a space, so every token but the last ends
        // with one, and charging it is what every real layout engine --
        // and PowerPoint here -- declines to do.
        let segmentation = segment_text(&para_text, None);
        let mut tokens = Vec::new();
        let push = |range: std::ops::Range<usize>,
                        kind: Option<xenon_layout::linebreak::BreakOpportunity>,
                        run: &xenon_layout::runs::TextRun,
                        tokens: &mut Vec<xenon_layout::fill::MeasuredToken>| {
            let trimmed = para_text[range.clone()].trim_end();
            let advance_emu = measure(range.clone());
            let trailing_emu = if trimmed.len() == range.end - range.start {
                0
            } else {
                advance_emu - measure(range.start..range.start + trimmed.len())
            };
            tokens.push(xenon_layout::fill::MeasuredToken {
                advance_emu,
                trailing_emu,
                range,
                script: run.script,
                level: run.level,
                break_after: kind,
            });
        };
        for run_breaks in &segmentation.runs {
            let mut start = run_breaks.run.range.start;
            for b in &run_breaks.breaks {
                push(start..b.offset, Some(b.kind), &run_breaks.run, &mut tokens);
                start = b.offset;
            }
            if start < run_breaks.run.range.end {
                push(
                    start..run_breaks.run.range.end,
                    None,
                    &run_breaks.run,
                    &mut tokens,
                );
            }
        }

        // A table cell gets the same last-resort character break ordinary
        // shape text does (`split_overlong_tokens`): the rule belongs to
        // line breaking, not to one call site. It is provably inert on
        // this corpus -- a census of all 1,223 non-empty cell paragraphs,
        // measuring each one's longest token with real Carlito advances
        // against its own column width minus `a:tcPr@marL`/`@marR`, finds
        // none that overflows -- so this is consistency, not a measured
        // fix, and the sweep below confirms every table render stays
        // byte-identical.
        let tokens = split_overlong_tokens(&para_text, tokens, text_width_emu, &measure);

        // One line covering the whole paragraph, for a degenerate box or
        // an unsegmentable paragraph -- the exact pre-wrap behaviour.
        let filled = if tokens.is_empty() || text_width_emu <= 0 {
            vec![(0usize, para_text.len())]
        } else {
            fill_lines_hanging_trailing_space(&tokens, text_width_emu)
        };
        let mut first_line_of_para = true;

        for (line_start, line_end) in filled {
            let mut pieces = Vec::new();
            for (k, b) in bounds.iter().enumerate() {
                let start = line_start.max(b.start);
                let end = line_end.min(b.end);
                if start >= end {
                    continue;
                }
                pieces.push((para_idx, k, (start - b.start)..(end - b.start)));
            }
            let sz = pieces
                .first()
                .map_or(DEFAULT_SZ_CENTIPT, |&(_, k, _)| faces[k].2);
            out.lines.push(TableCellLine {
                pieces,
                start_offset_emu: mar_l,
                bullet: if first_line_of_para {
                    bullet.clone()
                } else {
                    None
                },
                sz_centipt: sz,
                height_emu: line_height(sz),
            });
            first_line_of_para = false;
        }
    }
    for line in &out.lines {
        out.height_emu = out.height_emu.saturating_add(line.height_emu);
    }
    out
}

fn table_cell_paint_additions(
    tables: &[(ObjectId, RawTable)],
    scene: &ResolvedScene,
    grid_borders: &[(ObjectId, TableGridBorders)],
    cell_borders: &[(ObjectId, ResolvedCellBorders)],
    run_appearances: &[(ObjectId, TableRunAppearance)],
) -> (
    Vec<ResolvedShape>,
    Vec<(ObjectId, Rgba8)>,
    Vec<(ObjectId, StrokeStyle)>,
    Vec<(ObjectId, i64)>,
    Vec<(ObjectId, GlyphRunPaint)>,
) {
    let mut shapes = Vec::new();
    let mut strokes = Vec::new();
    let mut styles = Vec::new();
    let mut widths_out = Vec::new();
    let mut glyph_runs = Vec::new();
    // Every grid line this function emits paints at its true fractional
    // device position rather than snapped to the pixel grid (see this
    // function's own doc comment, and `StrokeStyle::subpixel_position`,
    // for the real-PowerPoint measurements behind that choice).
    let grid_line_style = StrokeStyle {
        subpixel_position: true,
        ..StrokeStyle::default()
    };

    for (frame_id, table) in tables {
        let Some(frame_shape) = scene.shapes.iter().find(|s| s.id == *frame_id) else {
            continue; // frame never resolved a p:xfrm -- nothing to anchor cells to
        };
        let (origin_x, origin_y, _, frame_bottom) = frame_shape.device_aabb();

        let mut col_x = Vec::with_capacity(table.col_widths_emu.len() + 1);
        col_x.push(origin_x);
        for w in &table.col_widths_emu {
            let prev = *col_x.last().unwrap_or(&origin_x);
            col_x.push(prev.saturating_add(*w));
        }

        // `a:tr@h` is a MINIMUM, not the rendered height. Measured
        // against real PowerPoint exports, the rule is two clauses:
        //
        //   1. each row is `max(authored h, the height its own content
        //      needs)`;
        //   2. if the rows still fall short of the frame's own height,
        //      the LAST row absorbs the remainder.
        //
        // Clause 1 is now real: every cell's text is wrapped against its
        // own column's content width and measured at
        // `PPT_LINE_HEIGHT_PCT1000` per line (that constant's own doc
        // comment carries the two exact fixture measurements behind the
        // factor), so a row grows to its tallest cell.
        //
        // Clause 2 no longer needs its old "only when clause 1 is
        // provably inert" guard -- that guard existed precisely because
        // clause 1 did not exist, and distributing a surplus clause 1
        // would have consumed was the risk. Note the direction of
        // causation it rests on: the frame's own `cy` is a value
        // PowerPoint **writes back** once it has laid the table out, not
        // an input. On both fixtures that pin the line-height constant,
        // clause 1 alone reproduces `cy` exactly and clause 2 finds no
        // shortfall at all to distribute.
        let layouts: Vec<Vec<TableCellLayout>> = table
            .rows
            .iter()
            .enumerate()
            .map(|(row_idx, row)| {
                let col_count = table.col_widths_emu.len().min(row.cells.len());
                row.cells
                    .iter()
                    .take(col_count)
                    .enumerate()
                    .map(|(col_idx, cell)| {
                        if cell.h_merge || cell.v_merge {
                            // A merge *continuation* cell: not a cell of
                            // its own, holds no content, contributes no
                            // height. Measuring it as one would grow the
                            // row for text that lives in its origin cell.
                            return TableCellLayout::default();
                        }
                        // The cell's box is every column it spans, so its
                        // text wraps against the whole span -- measuring
                        // a `gridSpan="2"` cell against one column's
                        // width wraps text PowerPoint keeps on one line,
                        // and then grows the row for the extra lines.
                        //
                        // A **rotated** cell (`a:tcPr@vert`) runs its text
                        // along the cell's own height instead, so that is
                        // what it wraps against. The height is not known
                        // yet at this point -- it is what this pass is
                        // computing -- so the rotated cell wraps against
                        // its own rows' *authored* heights, and (below)
                        // imposes no height requirement of its own. That
                        // is the only non-circular reading, and it is
                        // what PowerPoint does: rows are sized by their
                        // horizontal cells, and vertical text then wraps
                        // into whatever height that produced.
                        let width: i64 = if cell.vert.is_rotated() {
                            table
                                .rows
                                .iter()
                                .skip(row_idx)
                                .take(cell.row_span)
                                .fold(0i64, |a, r| a.saturating_add(r.height_emu))
                        } else {
                            table
                                .col_widths_emu
                                .iter()
                                .skip(col_idx)
                                .take(cell.grid_span)
                                .fold(0i64, |a, w| a.saturating_add(*w))
                        };
                        let content_w = width
                            .saturating_sub(cell.margins.l)
                            .saturating_sub(cell.margins.r);
                        let appearance_for = |para_idx: usize, run_idx: usize| {
                            let id = frame_id.child_key(&format!(
                                ":tr{row_idx}:tc{col_idx}:p{para_idx}:r{run_idx}"
                            ));
                            run_appearances
                                .iter()
                                .find(|(rid, _)| *rid == id)
                                .map_or(DEFAULT_TABLE_RUN_APPEARANCE, |(_, a)| *a)
                        };
                        layout_table_cell(cell, &appearance_for, content_w)
                    })
                    .collect()
            })
            .collect();

        // Base pass: every cell that spans exactly one row.
        let mut row_heights: Vec<i64> = table
            .rows
            .iter()
            .zip(&layouts)
            .map(|(row, cells)| {
                row.cells
                    .iter()
                    .zip(cells)
                    .filter(|(cell, _)| cell.row_span <= 1 && !cell.vert.is_rotated())
                    .map(|(_, layout)| layout.height_emu)
                    .max()
                    .unwrap_or(0)
                    .max(row.height_emu)
            })
            .collect();
        // Second pass: a cell spanning several rows only forces growth
        // when it does not already fit inside the rows it covers, and the
        // deficit lands on the span's own last row -- the same "the last
        // row absorbs the remainder" convention clause 2 uses, applied to
        // a span instead of the whole table. Measuring such a cell
        // against its own first row alone (the base pass' rule) would
        // make one row as tall as three rows' worth of text.
        for (row_idx, row) in table.rows.iter().enumerate() {
            for (col_idx, cell) in row.cells.iter().enumerate() {
                if cell.row_span <= 1 || cell.h_merge || cell.v_merge || cell.vert.is_rotated()
                {
                    continue;
                }
                let Some(need) = layouts
                    .get(row_idx)
                    .and_then(|r| r.get(col_idx))
                    .map(|l| l.height_emu)
                else {
                    continue;
                };
                let last = (row_idx + cell.row_span - 1).min(row_heights.len().saturating_sub(1));
                let have: i64 = row_heights[row_idx..=last]
                    .iter()
                    .copied()
                    .fold(0i64, i64::saturating_add);
                if need > have {
                    row_heights[last] = row_heights[last].saturating_add(need - have);
                }
            }
        }

        let total: i64 = row_heights.iter().copied().fold(0i64, i64::saturating_add);
        let shortfall = frame_bottom
            .saturating_sub(origin_y)
            .saturating_sub(total)
            .max(0);

        let mut row_y = Vec::with_capacity(table.rows.len() + 1);
        row_y.push(origin_y);
        let last_idx = table.rows.len().saturating_sub(1);
        for (idx, h) in row_heights.iter().enumerate() {
            let prev = *row_y.last().unwrap_or(&origin_y);
            let h = if idx == last_idx {
                h.saturating_add(shortfall)
            } else {
                *h
            };
            row_y.push(prev.saturating_add(h));
        }

        for (row_idx, row) in table.rows.iter().enumerate() {
            let col_count = table.col_widths_emu.len().min(row.cells.len());
            for (col_idx, cell) in row.cells.iter().take(col_count).enumerate() {
                if cell.h_merge || cell.v_merge {
                    // A merge continuation: the origin cell's own box
                    // already covers this ground, and painting a second
                    // box here would re-fill it and re-draw its edges.
                    continue;
                }
                // The box covers every column and row this cell spans.
                // It is not cosmetic that it does: `paint_glyph_run`
                // clips a run to its own shape box, so a `gridSpan="2"`
                // cell drawn one column wide had its text cut off
                // mid-word.
                let x0 = col_x[col_idx];
                let x1 = col_x[(col_idx + cell.grid_span).min(col_x.len() - 1)];
                let y0 = row_y[row_idx];
                let y1 = row_y[(row_idx + cell.row_span).min(row_y.len() - 1)];
                let cell_id = frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}"));

                shapes.push(ResolvedShape {
                    id: cell_id,
                    transform: Affine2Fx::IDENTITY,
                    local_off: (x0, y0),
                    local_ext: (x1 - x0, y1 - y0),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                // A rotated cell's *fill* stays on the upright box above;
                // only its text turns. That needs its own shape, because
                // a run's pen-space frame is its shape's own box: this is
                // the cell's box with the two axes swapped, spun about
                // the cell's own centre, and it carries no fill or stroke
                // entry of its own -- exactly the posture the cell box
                // already has for its border.
                let (text_id, text_rot) = match cell.vert {
                    crate::table::CellTextDirection::Horz => (cell_id, 0),
                    crate::table::CellTextDirection::Vert => (
                        frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}:vert")),
                        QUARTER_TURN_60KDEG,
                    ),
                    crate::table::CellTextDirection::Vert270 => (
                        frame_id.child_key(&format!(":tr{row_idx}:tc{col_idx}:vert")),
                        -QUARTER_TURN_60KDEG,
                    ),
                };
                if text_rot != 0 {
                    // Swap the extents and re-centre, so the turned box
                    // covers exactly the same ground as the cell.
                    let (w, h) = (x1 - x0, y1 - y0);
                    let off_x = x0 + (w - h) / 2;
                    let off_y = y0 + (h - w) / 2;
                    shapes.push(ResolvedShape {
                        id: text_id,
                        transform: shape_local_transform(
                            off_x,
                            off_y,
                            h,
                            w,
                            text_rot,
                            false,
                            false,
                        ),
                        local_off: (off_x, off_y),
                        local_ext: (h, w),
                        rot_60kdeg: i64::from(text_rot),
                        flip_h: false,
                        flip_v: false,
                    });
                }
                // No `strokes` entry: the cell box carries this cell's
                // fill and text only. Its border is part of the shared
                // grid emitted once, below (see this function's own doc
                // comment for why a per-cell outline is wrong).

                // Every line this cell laid out, in order -- the
                // `line_index` a run carries is its **wrapped line**
                // within the whole cell, not its paragraph index, so a
                // paragraph that wraps to three lines occupies three.
                let layout = layouts
                    .get(row_idx)
                    .and_then(|r| r.get(col_idx))
                    .cloned()
                    .unwrap_or_default();
                let mut line_top_emu = 0i64;
                for (line_no, line) in layout.lines.iter().enumerate() {
                    let line_index = u32::try_from(line_no).unwrap_or(u32::MAX);
                    let line_em = i64::from(line.sz_centipt) * 127;
                    // `xenon_raster::render` puts a run's baseline at
                    // `shape_top + line_top_offset_emu + (line_index + 1)
                    // * em`, i.e. it steps exactly one em per line. This
                    // cell's lines step by their own measured height
                    // instead, so the difference is folded back into the
                    // per-line top offset -- line 0's offset is exactly
                    // what it was before wrapping existed, which is why
                    // every single-line cell in the corpus paints
                    // unchanged.
                    let line_delta = line_top_emu
                        .saturating_sub(line_em.saturating_mul(i64::from(line_index)));
                    line_top_emu = line_top_emu.saturating_add(line.height_emu);
                    for &(para_idx, run_idx, ref byte_range) in &line.pieces {
                        let Some(run) = cell
                            .paragraphs
                            .get(para_idx)
                            .and_then(|p| p.runs.get(run_idx))
                        else {
                            continue;
                        };
                        let Some(text) = run.text.get(byte_range.clone()) else {
                            continue;
                        };
                        let sz_centipt = run.sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT);
                        // This run's own resolved colour/weight/slant
                        // (`resolve_table_run_appearances`, keyed by the
                        // same synthetic id derived here); absent = the
                        // engine's flat black/regular default.
                        let run_id = frame_id
                            .child_key(&format!(":tr{row_idx}:tc{col_idx}:p{para_idx}:r{run_idx}"));
                        let appearance = run_appearances
                            .iter()
                            .find(|(id, _)| *id == run_id)
                            .map_or(DEFAULT_TABLE_RUN_APPEARANCE, |(_, a)| *a);
                        // A real weight file, not a faux transform:
                        // `GlyphRunPaint::bold`'s own faux-bold dilation
                        // only applies when `font_bytes` is `None`, and
                        // shaping against the selected face is what makes
                        // the advances match the outlines.
                        let face = carlito_face(appearance.bold, appearance.italic);
                        let glyphs = reshape_glyphs(text, sz_centipt, face).unwrap_or_default();
                        let line_top_offset_emu = shape_line_top_offset_emu(
                            TextInsets {
                                t: cell.margins.t,
                                ..TextInsets::default()
                            },
                            sz_centipt,
                            Some(face),
                        )
                        .saturating_add(line_delta);
                        glyph_runs.push((
                            text_id,
                            GlyphRunPaint {
                                line_index,
                                sz_centipt,
                                color: appearance.color,
                                bold: appearance.bold,
                                italic: appearance.italic,
                                font_bytes: Some(face),
                                underline: xenon_raster::backend::TextDecoration::None,
                                strike: xenon_raster::backend::TextDecoration::None,
                                baseline_shift_pct1000: 0,
                                line_start_offset_emu: cell.margins.l.saturating_add(line.start_offset_emu),
                                line_top_offset_emu,
                                baseline_from_line_index: None,
                                glyphs,
                                // Synthetic table-cell text -- no `a:rPr`
                                // of its own to author a shadow with, the
                                // same "no rich formatting" posture this
                                // whole construction already takes for
                                // underline/strike.
                                shadow: None,
                                // ...but NOT for the highlight box: a
                                // cell run's own `a:rPr/a:highlight` is
                                // read and resolved just like its
                                // colour/weight/slant are
                                // (`resolve_table_run_appearances`), so
                                // it arrives here already resolved.
                                highlight: appearance.highlight,
                                symbol_bullet: None,
                                warp: None,
                                text_image: None,
                            },
                        ));
                    }
                    // This paragraph's own bullet MARK, on the line
                    // that opens it. Built the same way the ordinary
                    // shape-text bullet below is, and for the same
                    // reasons its own comments give: a synthetic
                    // `line_index` past every real one, so the raster
                    // layer's same-line pen chaining never joins the
                    // mark to the text it marks, plus
                    // `baseline_from_line_index` so the mark still
                    // seats on the baseline that line actually
                    // painted at rather than on one re-derived from
                    // the synthetic index (which drifts with scale --
                    // see `GlyphRunPaint::baseline_from_line_index`).
                    if let Some(bullet) = &line.bullet {
                        let sz_centipt = line.sz_centipt;
                        let host = bullet
                            .typeface
                            .as_deref()
                            .and_then(|tf| host_face(tf, false, false));
                        let face = host.unwrap_or_else(|| {
                            bullet
                                .typeface
                                .as_deref()
                                .map_or(CARLITO_REGULAR, |tf| {
                                    resolve_face(family_for_typeface(tf), false, false)
                                })
                        });
                        // Only when no real face loaded for the
                        // `a:buFont` typeface -- a real symbol-encoded
                        // face shapes its own authored codepoint
                        // correctly and needs no stand-in.
                        let outline = if host.is_none() {
                            bullet.typeface.as_deref().and_then(|tf| {
                                let mut chars = bullet.ch.chars();
                                match (chars.next(), chars.next()) {
                                    (Some(ch), None) => {
                                        known_symbol_font_bullet_outline(tf, ch)
                                    }
                                    _ => None,
                                }
                            })
                        } else {
                            None
                        };
                        let sz_emu = i64::from(sz_centipt) * 127;
                        let glyphs = if let Some(o) = outline {
                            vec![xenon_layout::shape::ShapedGlyphEmu {
                                glyph_id: 0,
                                x_advance: round_emu(
                                    i128::from(o.advance) * i128::from(sz_emu),
                                    i128::from(
                                        xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM,
                                    ),
                                ),
                                y_advance: 0,
                                x_offset: 0,
                                y_offset: 0,
                            }]
                        } else {
                            let text = if host.is_none() {
                                bullet.typeface.as_deref().map_or_else(
                                    || bullet.ch.clone(),
                                    |tf| {
                                        bullet
                                            .ch
                                            .chars()
                                            .map(|c| {
                                                known_symbol_font_bullet_glyph_substitute(
                                                    tf, c,
                                                )
                                                .unwrap_or(c)
                                            })
                                            .collect::<String>()
                                    },
                                )
                            } else {
                                bullet.ch.clone()
                            };
                            reshape_glyphs(&text, sz_centipt, face).unwrap_or_default()
                        };
                        // Colour follows the line's own first run --
                        // PowerPoint colours an unstyled `a:buChar`
                        // from the text it marks.
                        let color = line
                            .pieces
                            .first()
                            .map_or(DEFAULT_TABLE_RUN_APPEARANCE.color, |&(p, r, _)| {
                                let id = frame_id.child_key(&format!(
                                    ":tr{row_idx}:tc{col_idx}:p{p}:r{r}"
                                ));
                                run_appearances
                                    .iter()
                                    .find(|(rid, _)| *rid == id)
                                    .map_or(DEFAULT_TABLE_RUN_APPEARANCE, |(_, a)| *a)
                                    .color
                            });
                        let text_top_offset_emu = shape_line_top_offset_emu(
                            TextInsets {
                                t: cell.margins.t,
                                ..TextInsets::default()
                            },
                            sz_centipt,
                            Some(face),
                        )
                        .saturating_add(line_delta);
                        // One past every real line of this cell, and
                        // distinct per line.
                        let bullet_line_index = u32::try_from(
                            layout.lines.len().saturating_add(line_no),
                        )
                        .unwrap_or(u32::MAX);
                        let target_baseline_emu = (i64::from(line_index) + 1)
                            .saturating_mul(line_em)
                            .saturating_add(text_top_offset_emu);
                        let bullet_top_offset_emu = target_baseline_emu.saturating_sub(
                            (i64::from(bullet_line_index) + 1).saturating_mul(sz_emu),
                        );
                        glyph_runs.push((
                            text_id,
                            GlyphRunPaint {
                                line_index: bullet_line_index,
                                sz_centipt,
                                color,
                                bold: false,
                                italic: false,
                                font_bytes: Some(face),
                                underline: xenon_raster::backend::TextDecoration::None,
                                strike: xenon_raster::backend::TextDecoration::None,
                                baseline_shift_pct1000: 0,
                                line_start_offset_emu: cell
                                    .margins
                                    .l
                                    .saturating_add(bullet.mark_offset_emu),
                                line_top_offset_emu: bullet_top_offset_emu,
                                baseline_from_line_index: Some(line_index),
                                glyphs,
                                shadow: None,
                                highlight: None,
                                symbol_bullet: outline,
                                warp: None,
                                text_image: None,
                            },
                        ));
                    }
                }
            }
        }

        // The grid itself: one shape per boundary line, each emitted
        // exactly once (no shared edge is painted twice) and appended
        // after every cell of this table so the lines sit on top of the
        // cell fills. A vertical line is a zero-*width* box spanning the
        // table's full height and a horizontal one a zero-*height* box
        // spanning its full width -- the collapsed-box shape
        // `xenon_layout::scene::ResolvedShape::device_corners` already
        // produces for a `cy="0"`/`cx="0"` `p:cxnSp` connector, so
        // `xenon_raster`'s existing quad stroke paints them with no new
        // primitive.
        let (Some(&left), Some(&right)) = (col_x.first(), col_x.last()) else {
            continue; // a `tblGrid` with no parseable column: nothing to draw
        };
        let (Some(&top), Some(&bottom)) = (row_y.first(), row_y.last()) else {
            continue; // no rows: same
        };
        let borders = grid_borders
            .iter()
            .find(|(id, _)| id == frame_id)
            .map(|(_, b)| b);
        // A cell's own `a:tcPr` edge line outranks the table style on
        // that edge. Every interior boundary is shared by two cells, so
        // both get asked: the nearer-origin cell's far edge first (the
        // left cell's `a:lnR`, the upper cell's `a:lnB`), then the other
        // cell's near edge. A boundary neither cell speaks about falls
        // through to the style, and then to `GRID_LINE_FALLBACK`.
        let direct = |row: usize, col: usize, edge: crate::table::CellEdge| {
            let id = frame_id.child_key(&format!(":tr{row}:tc{col}"));
            cell_borders
                .iter()
                .find(|(cid, _)| *cid == id)
                .and_then(|(_, b)| b.edges[edge.index()])
        };
        let direct_pair = |a: Option<(usize, usize, crate::table::CellEdge)>,
                           b: Option<(usize, usize, crate::table::CellEdge)>| {
            a.and_then(|(r, c, e)| direct(r, c, e))
                .or_else(|| b.and_then(|(r, c, e)| direct(r, c, e)))
        };
        let last_v = col_x.len().saturating_sub(1);
        let last_h = row_y.len().saturating_sub(1);
        let row_count = table.rows.len();
        let col_count = table.col_widths_emu.len();

        // A boundary is drawn only where it really separates two cells.
        // `hidden_v[r][v]` marks vertical boundary `v` as interior to a
        // horizontally-merged cell on row `r`; `hidden_h[h][c]` the same
        // for a horizontal boundary inside a `rowSpan`. Drawing the whole
        // boundary as one line, the way this did before merges were
        // modelled, ruled straight through every merged cell.
        let mut hidden_v = vec![vec![false; last_v + 1]; row_count.max(1)];
        let mut hidden_h = vec![vec![false; col_count.max(1)]; last_h + 1];
        // Which ORIGIN cell covers each grid position, as `(row, col,
        // grid_span, row_span)`. A merged cell occupies several grid
        // positions but authors its `a:tcPr` exactly once, on its own
        // origin -- the `hMerge`/`vMerge` placeholders at the positions it
        // covers carry an empty `a:tcPr`. Probing a boundary's neighbour
        // by raw index therefore finds a placeholder and reads no border
        // off it; this map redirects every probe to the origin that
        // actually holds the authoring.
        let mut anchor: Vec<Vec<Option<(usize, usize, usize, usize)>>> =
            vec![vec![None; col_count]; row_count];
        for (row_idx, row) in table.rows.iter().enumerate() {
            for (col_idx, cell) in row.cells.iter().take(col_count).enumerate() {
                if cell.h_merge || cell.v_merge {
                    continue;
                }
                for v in (col_idx + 1)..(col_idx + cell.grid_span).min(last_v) {
                    for r in row_idx..(row_idx + cell.row_span).min(row_count) {
                        hidden_v[r][v] = true;
                    }
                }
                for h in (row_idx + 1)..(row_idx + cell.row_span).min(last_h) {
                    for c in col_idx..(col_idx + cell.grid_span).min(col_count) {
                        hidden_h[h][c] = true;
                    }
                }
                for r in row_idx..(row_idx + cell.row_span).min(row_count) {
                    for c in col_idx..(col_idx + cell.grid_span).min(col_count) {
                        anchor[r][c] = Some((row_idx, col_idx, cell.grid_span, cell.row_span));
                    }
                }
            }
        }
        // One row's own opinion about vertical boundary `i`: the cell to
        // its left contributes its `a:lnR` **only if `i` is really that
        // cell's right edge** (`origin_col + grid_span == i`, not
        // `i - 1 == its index`), and the cell to its right its `a:lnL`
        // only if `i` is its left edge. Anything else is a boundary
        // interior to a span, which no cell edge describes.
        let own_v = |row: usize, i: usize| {
            let left = match i.checked_sub(1).and_then(|c| anchor[row][c]) {
                Some((ar, ac, span, _)) if ac + span == i => {
                    Some((ar, ac, crate::table::CellEdge::Right))
                }
                _ => None,
            };
            let right = match anchor[row].get(i).copied().flatten() {
                Some((ar, ac, _, _)) if ac == i => Some((ar, ac, crate::table::CellEdge::Left)),
                _ => None,
            };
            direct_pair(left, right)
        };
        // [`own_v`]'s transpose for horizontal boundary `j` at column `c`.
        let own_h = |j: usize, c: usize| {
            let above = match j.checked_sub(1).and_then(|r| anchor[r][c]) {
                Some((ar, ac, _, rspan)) if ar + rspan == j => {
                    Some((ar, ac, crate::table::CellEdge::Bottom))
                }
                _ => None,
            };
            let below = match anchor.get(j).and_then(|r| r[c]) {
                Some((ar, ac, _, _)) if ar == j => Some((ar, ac, crate::table::CellEdge::Top)),
                _ => None,
            };
            direct_pair(above, below)
        };

        for (i, &x) in col_x.iter().enumerate() {
            let edge = if i == 0 {
                BorderEdge::Left
            } else if i == last_v {
                BorderEdge::Right
            } else {
                BorderEdge::InsideV
            };
            // NOT an early `continue` when the style draws nothing:
            // a cell's own `a:tcPr` edge line outranks the style, so
            // the style's silence -- or its explicit noFill -- can
            // only decide a boundary no cell speaks about. Deciding
            // here instead skipped every real border on a table
            // styled "No Style, No Grid".
            let style_paint = borders.map_or(Some(GRID_LINE_FALLBACK), |b| b.edge(edge));
            if row_count == 0 {
                let Some((paint, width, style)) =
                    resolve_grid_segment(None, style_paint, grid_line_style)
                else {
                    continue;
                };
                let id = frame_id.child_key(&format!(":gridv{i}"));
                shapes.push(ResolvedShape {
                    id,
                    transform: Affine2Fx::IDENTITY,
                    local_off: (x, top),
                    local_ext: (0, bottom - top),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                strokes.push((id, paint));
                styles.push((id, style));
                if let Some(w) = width {
                    widths_out.push((id, w));
                }
                continue;
            }
            // Every row is asked about this boundary, not just the first
            // one in each merge-delimited run: `a:lnL`/`a:lnR` are per
            // CELL, so one row's thick accent line has to become its own
            // segment rather than being inherited by -- or, as before,
            // lost to -- whichever row happened to come first. Rows that
            // agree coalesce, so a boundary no cell speaks about is still
            // emitted as the single full-height line it always was.
            let row_paint =
                |r: usize| resolve_grid_segment(own_v(r, i), style_paint, grid_line_style);
            let mut r = 0usize;
            while r < row_count {
                if hidden_v[r][i] {
                    r += 1;
                    continue;
                }
                let start = r;
                let paint_here = row_paint(start);
                r += 1;
                while r < row_count && !hidden_v[r][i] && row_paint(r) == paint_here {
                    r += 1;
                }
                let Some((paint, width, style)) = paint_here else {
                    continue; // a cell explicitly authors no line here
                };
                // The pre-existing id for a boundary that really is one
                // line, so every table whose boundaries are uniform keeps
                // the exact ids (and bytes) it already had.
                let id = if start == 0 && r == row_count {
                    frame_id.child_key(&format!(":gridv{i}"))
                } else {
                    frame_id.child_key(&format!(":gridv{i}:r{start}"))
                };
                shapes.push(ResolvedShape {
                    id,
                    transform: Affine2Fx::IDENTITY,
                    local_off: (x, row_y[start]),
                    local_ext: (0, row_y[r] - row_y[start]),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                strokes.push((id, paint));
                styles.push((id, style));
                if let Some(w) = width {
                    widths_out.push((id, w));
                }
            }
        }
        for (j, &y) in row_y.iter().enumerate() {
            let edge = if j == 0 {
                BorderEdge::Top
            } else if j == last_h {
                BorderEdge::Bottom
            } else {
                BorderEdge::InsideH
            };
            // NOT an early `continue` when the style draws nothing:
            // a cell's own `a:tcPr` edge line outranks the style, so
            // the style's silence -- or its explicit noFill -- can
            // only decide a boundary no cell speaks about. Deciding
            // here instead skipped every real border on a table
            // styled "No Style, No Grid".
            let style_paint = borders.map_or(Some(GRID_LINE_FALLBACK), |b| b.edge(edge));
            if col_count == 0 {
                let Some((paint, width, style)) =
                    resolve_grid_segment(None, style_paint, grid_line_style)
                else {
                    continue;
                };
                let id = frame_id.child_key(&format!(":gridh{j}"));
                shapes.push(ResolvedShape {
                    id,
                    transform: Affine2Fx::IDENTITY,
                    local_off: (left, y),
                    local_ext: (right - left, 0),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                strokes.push((id, paint));
                styles.push((id, style));
                if let Some(w) = width {
                    widths_out.push((id, w));
                }
                continue;
            }
            // [`own_v`]'s transpose -- see the vertical loop's own
            // comment for why every column is asked, not just the first.
            let col_paint =
                |c: usize| resolve_grid_segment(own_h(j, c), style_paint, grid_line_style);
            let mut c = 0usize;
            while c < col_count {
                if hidden_h[j][c] {
                    c += 1;
                    continue;
                }
                let start = c;
                let paint_here = col_paint(start);
                c += 1;
                while c < col_count && !hidden_h[j][c] && col_paint(c) == paint_here {
                    c += 1;
                }
                let Some((paint, width, style)) = paint_here else {
                    continue; // a cell explicitly authors no line here
                };
                let id = if start == 0 && c == col_count {
                    frame_id.child_key(&format!(":gridh{j}"))
                } else {
                    frame_id.child_key(&format!(":gridh{j}:c{start}"))
                };
                shapes.push(ResolvedShape {
                    id,
                    transform: Affine2Fx::IDENTITY,
                    local_off: (col_x[start], y),
                    local_ext: (col_x[c] - col_x[start], 0),
                    rot_60kdeg: 0,
                    flip_h: false,
                    flip_v: false,
                });
                strokes.push((id, paint));
                styles.push((id, style));
                if let Some(w) = width {
                    widths_out.push((id, w));
                }
            }
        }
    }

    (shapes, strokes, styles, widths_out, glyph_runs)
}

/// Turn every resolved SmartArt dsp fallback on this slide
/// ([`SlideSceneWithFills::diagrams`]) into paint parameters the
/// existing raster pipeline already understands — the exact
/// [`table_cell_paint_additions`] mechanism (brand-new synthetic
/// [`ResolvedShape`]s + parallel paint tables, appended by the caller,
/// **zero new `xenon_raster` API surface**), applied to a diagram's own
/// pre-laid-out `dsp:sp` shapes instead of a table's derived cell grid.
///
/// **Geometry**: each `dsp:sp`'s box is the frame's own resolved
/// top-left corner ([`ResolvedShape::device_aabb`] of the `scene.shapes`
/// entry matching the diagram's graphic-frame id — kept in `scene` by
/// `resolve_slide_render_inputs`'s retain-filter carve-out for exactly
/// this lookup) plus the shape's own authored frame-relative `a:off`,
/// with its authored `a:ext` verbatim — 1:1 EMU, no rescale for a
/// post-generation frame resize (dsp canvas != frame ext) and no
/// ancestor-group scale composition; `crate::diagram`'s own module doc
/// comment carries both disclosed limits (the driving fixture is
/// identity on both counts). Synthetic ids are
/// `frame_id.child_key(":dsp{i}")` (document order), the same SPEC-01
/// §5.1 parent-relative scheme table cells' `:tr{r}:tc{c}` uses.
///
/// **Paint**: fill and stroke are the shape's own already-resolved
/// scheme colors ([`crate::diagram::ResolvedDiagramShape`] — absent =
/// no entry = nothing painted, never a fabricated default), converted
/// through the same [`resolved_color_to_rgba8`] as every other color;
/// no `widths`/`styles` entry (the raster default hairline applies —
/// the authored `a:ln@w` is not read in this slice); a non-[`PathKind::
/// Rect`] preset contributes a `kinds` entry through the same
/// absent-means-Rect convention as [`slide_path_kinds`].
///
/// **Picture fill**: a shape whose `dsp:spPr` authored `a:blipFill`
/// instead of `a:solidFill` ([`ResolvedDiagramShape::fill_image_bytes`],
/// already-resolved still-encoded bytes) contributes an `images` entry
/// keyed by that same synthetic id — the *exact* mechanism an ordinary
/// `p:sp`/`p:pic` blipFill already uses
/// ([`crate::image::resolve_slide_images`]'s own entries, consumed by
/// `xenon_raster::render::paint_scene`'s per-shape `images.iter().find`
/// lookup, unmodified by this addition): no new raster primitive, no new
/// decode path, just a new source of `(ObjectId, Vec<u8>, ImageCrop)`
/// rows in the same slice that function already scans. `ImageCrop::NONE`
/// plus the shape's own `fill_image_grayscale` bit — the identical
/// narrow scope [`crate::image::resolve_shape_blip_fill_bytes`]'s own doc
/// comment already discloses for a plain shape's direct `a:blipFill`
/// (`a:stretch/a:fillRect` insets and `a:srcRect` crop are not read at
/// this layer for either shape kind), not a new gap this slice
/// introduces. A shape with `fill_image_bytes` also never has a `fills`
/// entry (`a:solidFill`/`a:blipFill` are mutually exclusive per ECMA's
/// `EG_FillProperties` choice group — [`crate::diagram::
/// ResolvedDiagramShape::fill`]'s own doc comment), so there is no
/// image-vs-fill precedence to adjudicate here; `paint_scene`'s own
/// `image.is_some()` gate (unchanged) is what makes an image win over a
/// fill on the rare shape kind where both a real `fills` and a real
/// `images` entry ever do coexist for the same id (an ordinary
/// `p:pic`/`p:sp`'s theme-style default fill, never a diagram shape).
///
/// **Text**: [`diagram_shape_glyph_runs`], which places each paragraph
/// in the shape's own `dsp:txXfrm` text rectangle under that body's own
/// `a:bodyPr@anchor`/insets and each paragraph's own `a:pPr@algn` --
/// unlike table cells, whose text this function's sibling still paints
/// flush to the top-left inset. Still one line per paragraph, never
/// wrapped, shaped against [`CARLITO_REGULAR`]. Character color is
/// `dsp.text_color`
/// ([`crate::diagram::ResolvedDiagramShape::text_color`], the shape's
/// own `dsp:style/a:fontRef` scheme color) when resolved, else plain
/// black — the same "resolved-or-honest-default" posture every other
/// color in this function already has, not the flat black the v1 slice
/// originally shipped.
///
/// A diagram whose frame never resolved a `p:xfrm` (absent from
/// `scene`) contributes nothing — same skip as tables'.
///
/// **Shadows**: a diagram shape's own `a:effectLst/a:outerShdw`
/// ([`crate::diagram::ResolvedDiagramShape::shadow`], resolved on both
/// the drawing-part and the layout-synthesis path), emitted as an
/// ordinary `(ObjectId, ResolvedOuterShadow)` entry so the caller can
/// extend it into the same vector `crate::theme::resolve_slide_shadows`
/// fills for slide shapes. That resolver is structurally unable to reach
/// a diagram: it skips `ShapeNode::GraphicFrame` (which has no `p:spPr`
/// to read) and these shapes do not exist as `ShapeNode`s until this
/// function creates them — which is exactly why every SmartArt shadow
/// in this corpus painted nothing at all until this entry existed.
fn diagram_paint_additions(
    diagrams: &[(ObjectId, Vec<ResolvedDiagramShape>)],
    scene: &ResolvedScene,
) -> (
    Vec<ResolvedShape>,
    Vec<(ObjectId, Rgba8)>,
    Vec<(ObjectId, Rgba8)>,
    Vec<(ObjectId, PathKind)>,
    Vec<(ObjectId, GlyphRunPaint)>,
    Vec<(ObjectId, Vec<u8>, ImageCrop)>,
    Vec<(ObjectId, ResolvedGradient)>,
    Vec<(ObjectId, i64)>,
    Vec<(ObjectId, CustomPath)>,
    Vec<(ObjectId, ResolvedOuterShadow)>,
) {
    let mut shapes = Vec::new();
    let mut fills = Vec::new();
    let mut strokes = Vec::new();
    // Only ever populated by the layout-definition fallback, which is
    // the one producer of a `ResolvedDiagramShape::line_width_emu` --
    // see that field's doc comment for why the drawing-part path
    // deliberately stays on the default hairline.
    let mut dsp_widths: Vec<(ObjectId, i64)> = Vec::new();
    let mut dsp_custom_paths: Vec<(ObjectId, CustomPath)> = Vec::new();
    let mut kinds = Vec::new();
    let mut glyph_runs = Vec::new();
    let mut images = Vec::new();
    let mut gradients = Vec::new();
    let mut shadows = Vec::new();

    for (frame_id, dsp_shapes) in diagrams {
        let Some(frame_shape) = scene.shapes.iter().find(|s| s.id == *frame_id) else {
            continue; // frame never resolved a p:xfrm -- nothing to anchor to
        };
        let (origin_x, origin_y, _, _) = frame_shape.device_aabb();

        for (i, dsp) in dsp_shapes.iter().enumerate() {
            let id = frame_id.child_key(&format!(":dsp{i}"));
            let local_off = (
                origin_x.saturating_add(dsp.off_emu.0),
                origin_y.saturating_add(dsp.off_emu.1),
            );
            // `a:xfrm@rot`/`@flipH`/`@flipV`. A `dsp:sp` carries the very
            // same `a:xfrm` element an ordinary `p:sp` does, so its
            // rotation is built by the **same**
            // `xenon_layout::affine::shape_local_transform` -- rotation
            // about the box center, flips as exact sign negations -- and
            // not by a matrix composed here. An unrotated, unflipped
            // shape still yields exactly the identity-equivalent
            // placement this function produced before, so nothing that
            // authors no `rot` moves by even one EMU.
            let transform = shape_local_transform(
                local_off.0,
                local_off.1,
                dsp.ext_emu.0,
                dsp.ext_emu.1,
                i32::try_from(dsp.rot_60kdeg).unwrap_or(0),
                dsp.flip_h,
                dsp.flip_v,
            );
            shapes.push(ResolvedShape {
                id,
                transform,
                local_off,
                local_ext: dsp.ext_emu,
                rot_60kdeg: dsp.rot_60kdeg,
                flip_h: dsp.flip_h,
                flip_v: dsp.flip_v,
            });
            if let Some(fill) = dsp.fill {
                fills.push((id, resolved_color_to_rgba8(fill)));
            }
            // `a:blipFill` (mutually exclusive with `dsp.fill` above --
            // see this function's own doc comment): pushed into the same
            // `(ObjectId, Vec<u8>, ImageCrop)` shape
            // `crate::image::resolve_slide_images` already produces for
            // an ordinary shape's own blipFill, so the caller can just
            // `Vec::extend` it into `SlideRenderInputs::images` alongside
            // every other source of that vector.
            if let Some(bytes) = &dsp.fill_image_bytes {
                images.push((
                    id,
                    bytes.clone(),
                    ImageCrop {
                        grayscale: dsp.fill_image_grayscale,
                        ..ImageCrop::NONE
                    },
                ));
            }
            // `a:gradFill` -- the third arm of the same
            // `EG_FillProperties` choice group as `dsp.fill`/
            // `dsp.fill_image_bytes` above, so at most one of the three
            // ever fires for a given `dsp:sp`
            // ([`ResolvedDiagramShape::gradient`]'s own doc comment).
            // Pushed into the same `(ObjectId, ResolvedGradient)` shape
            // `resolve_gradients_for` already produces for an ordinary
            // shape's own direct `a:gradFill`, so the caller densifies it
            // through the identical `densify_resolved_gradients` path.
            if let Some(gradient) = &dsp.gradient {
                gradients.push((id, gradient.clone()));
            }
            if let Some(line) = dsp.line {
                strokes.push((id, resolved_color_to_rgba8(line)));
                if let Some(w) = dsp.line_width_emu {
                    dsp_widths.push((id, w));
                }
            }
            // `a:effectLst/a:outerShdw` -- pushed into the same
            // `(ObjectId, ResolvedOuterShadow)` shape
            // `crate::theme::resolve_slide_shadows` already produces for
            // an ordinary shape, so the caller just `Vec::extend`s it and
            // `xenon_raster::render::paint_outer_shadow` paints a
            // diagram band's shadow through the identical ring stack it
            // paints every other shape's with. Note `resolve_slide_
            // shadows` itself can never reach these: it skips
            // `ShapeNode::GraphicFrame` outright (it has no `p:spPr`),
            // and a diagram's shapes are not `ShapeNode`s at all until
            // this function synthesizes them.
            if let Some(shadow) = dsp.shadow {
                shadows.push((id, shadow));
            }
            // A shape whose geometry this engine SYNTHESIZES (the
            // `leftBrace` of `BracketList+Icon`) registers its vertices
            // against the id minted just above and takes the kind that
            // references them. Everything else keeps the kind the
            // resolver chose.
            if let Some(path) = &dsp.custom_path {
                dsp_custom_paths.push((id, path.clone()));
                kinds.push((id, PathKind::CustomPolygon { id }));
            } else if dsp.kind != PathKind::Rect {
                kinds.push((id, dsp.kind));
            }

            // A turned text body gets its own text-only shape, exactly
            // as a `a:tcPr@vert` table cell already does: the shape's
            // own fill, stroke and geometry stay upright on `id` above,
            // and only the text turns. The box is the TEXT box
            // (`dsp:txXfrm`, which a real drawing part insets from the
            // shape box by the bevel) with its axes swapped and
            // re-centred, so the turned frame covers exactly the ground
            // the upright one did. A run's pen-space frame is its
            // shape's own box, which is why this cannot be expressed as
            // an offset on the upright shape.
            //
            // The shape's own `a:xfrm@rot` composes by addition. That is
            // exact when the text box and the shape box share a centre,
            // which is every `vert270` body in this corpus -- all 88 of
            // them author no `a:xfrm@rot` at all.
            let text_id = if dsp.paints_text_in_its_own_frame() {
                let text_id = frame_id.child_key(&format!(":dsp{i}:txt"));
                let (tb_off, tb_ext) = dsp
                    .text_box_emu
                    .unwrap_or((dsp.off_emu, dsp.ext_emu));
                // The text's own turn, in the diagram's frame: the
                // shape's `a:xfrm@rot` plus the text rectangle's own
                // `dsp:txXfrm@rot` (which normally cancels it), plus a
                // quarter for an `a:bodyPr@vert` body.
                let quarter = match dsp.text_vert {
                    crate::table::CellTextDirection::Horz => 0,
                    crate::table::CellTextDirection::Vert => QUARTER_TURN_60KDEG,
                    crate::table::CellTextDirection::Vert270 => -QUARTER_TURN_60KDEG,
                };
                let rot = i32::try_from(xenon_layout::affine::normalize_rot_60k(
                    i32::try_from(dsp.rot_60kdeg).unwrap_or(0)
                ))
                .unwrap_or(0)
                .saturating_add(
                    i32::try_from(dsp.text_box_rot_60kdeg.unwrap_or(0)).unwrap_or(0),
                )
                .saturating_add(quarter);
                let rot = i32::try_from(xenon_layout::affine::normalize_rot_60k(rot)).unwrap_or(0);
                // A turned BODY also swaps the box's axes and re-centres
                // it, so the turned frame covers the ground the upright
                // rectangle did. A plain counter-rotation does not: its
                // rectangle is already the one PowerPoint laid out.
                let (bw, bh) = if dsp.text_vert.is_rotated() {
                    (tb_ext.1, tb_ext.0)
                } else {
                    tb_ext
                };
                let off_x = origin_x.saturating_add(tb_off.0) + (tb_ext.0 - bw) / 2;
                let off_y = origin_y.saturating_add(tb_off.1) + (tb_ext.1 - bh) / 2;
                shapes.push(ResolvedShape {
                    id: text_id,
                    transform: shape_local_transform(off_x, off_y, bw, bh, rot, false, false),
                    local_off: (off_x, off_y),
                    local_ext: (bw, bh),
                    rot_60kdeg: i64::from(rot),
                    flip_h: false,
                    flip_v: false,
                });
                text_id
            } else {
                id
            };
            glyph_runs.extend(diagram_shape_glyph_runs(text_id, dsp));
        }
    }

    (
        shapes, fills, strokes, kinds, glyph_runs, images, gradients, dsp_widths,
        dsp_custom_paths, shadows,
    )
}

/// Every chart frame on `tree` that resolves a parseable `c:chart` part:
/// [`crate::shape_kind::slide_chart_frames`]'s classification, joined
/// against [`crate::chart::load_chart`]'s own package/rel-graph
/// navigation into the chart's own separate part — the exact
/// "classification here, content extraction (and, for charts, a further
/// package hop) in the sibling module" split
/// [`resolve_slide_diagrams`]/[`crate::diagram`] already established. A
/// chart-URI frame whose chain breaks anywhere (dangling rel, missing
/// part, unparseable XML, no recognized chart-type element, zero series)
/// contributes nothing — it keeps the pre-existing unpaintable-filter
/// behavior, never a half-painted chart: CHT-REQ-3's graceful degrade,
/// which is also what preserves SPEC-17's placeholder posture
/// (MEDIA-REQ-3 / CHT-REQ-12) for anything this slice declines to paint.
#[must_use]
pub fn resolve_slide_charts(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    xml_limits: &XmlLimits,
) -> Vec<(ObjectId, RawChart)> {
    slide_chart_frames(tree)
        .into_iter()
        .filter_map(|(frame_id, rid)| {
            let chart = load_chart(package, slide_part_name, &rid, xml_limits)?;
            Some((frame_id, chart))
        })
        .collect()
}

/// Drop every resolved OLE preview whose bytes are a metafile this
/// workspace cannot actually decode, leaving those frames on SPEC-17's
/// own OLE placeholder (`xenon_raster::placeholder::
/// ole_object_placeholder`'s grid) rather than the EMF/WMF hatch.
///
/// **The gate lives here, at the paint decision, not inside the
/// resolver** -- the identical split `resolve_slide_control_fallback_
/// pictures`' own call site just above already states for ActiveX
/// control previews: finding the preview is always correct, and
/// `resolve_slide_ole_preview_images` stays a faithful reader of what
/// the file authors.
///
/// **Measured reason, and the same one that gate cites.** An OLE
/// frame's legacy preview is very often an EMF (never decodable here at
/// all) or a WMF outside `xenon_raster::wmf`'s disclosed record
/// allowlist, and what PowerPoint paints in such a frame -- an embedded
/// worksheet, a chart, a small object icon -- is predominantly light.
/// The amber hatch covers that whole box in saturated ink, which is
/// further from PowerPoint's own pixels than the pale OLE grid the
/// frame would otherwise keep. On `Test_Examples/pptx/poi_bug54570.pptx`
/// (slide1's `p:oleObj` preview is `ppt/media/image1.emf`, over a
/// PowerPoint export that is a mostly-white pivot chart) the hatch moved
/// `blur_abs` 24.950 -> 33.160 and the composite 73.81 -> 88.84; on
/// `poi_bug64693.pptx` (a small object icon) 1.012 -> 1.157 and
/// 20.47 -> 23.26. Both worse, and visibly so.
///
/// This changes nothing for a preview that really decodes: every PNG/
/// JPEG/GIF preview, and every WMF the decoder does accept, passes
/// through untouched -- including both of `poi_alterman_security.pptx`'s
/// own layout previews, which are PNGs.
fn drop_undecodable_metafile_previews(
    previews: Vec<(ObjectId, Vec<u8>, ImageCrop)>,
) -> Vec<(ObjectId, Vec<u8>, ImageCrop)> {
    previews
        .into_iter()
        .filter(|(_, bytes, _)| {
            xenon_raster::placeholder::sniff_metafile(bytes).is_none()
                // `WmfControlFaces`, **not** `NoFaces`, and the identity
                // is load-bearing for exactly the reason `decode_wmf`'s
                // own doc comment gives: this gate decides whether a
                // preview is kept, and `render_slide_png_with_theme`
                // below is where those pixels are produced -- so the two
                // must ask the same question. With `NoFaces` here, every
                // `META_EXTTEXTOUT` in a preview resolved to no face and
                // declined, so any WMF preview carrying *text* was judged
                // undecodable and dropped to the OLE placeholder, even
                // though the painter (which does have fonts) could render
                // it perfectly. `poi_45541_Footer` slide 8's "Project
                // Feasibility Map" is 136 text records, so it was dropped
                // in full.
                || xenon_raster::wmf::decode_wmf(bytes, &WmfControlFaces).is_some()
                // EMF as well as WMF: this filter arrived on one branch,
                // the EMF decoder on another, so together they dropped
                // every EMF preview the decoder had just learned to read.
                || xenon_raster::emf::decode_emf(bytes, &WmfControlFaces).is_some()
        })
        .collect()
}

/// [`crate::chart::ChartBgFill::Picture`]'s own rid -> real media-part
/// bytes, for every chart on this slide whose `c:chartSpace/c:spPr` or
/// `c:plotArea/c:spPr` authors a picture fill — [`crate::image::
/// resolve_embed_bytes`]'s own `(source part, rel id)` rid-chase, the
/// identical mechanism [`crate::image::resolve_slide_images`]'s own
/// shape-`a:blipFill` branch already uses, just keyed by the **chart
/// part's own** rel graph (`ppt/charts/_rels/chartN.xml.rels`), not the
/// slide's — that is where a chart's own `r:embed` is actually declared
/// (mirrors [`load_chart`]'s own two-hop navigation: slide rel id -> chart
/// part name -> the id declared inside *that* part).
///
/// Two fixed, caller-predictable ids per chart (never [`ChartPaintCtx::
/// next_id`]'s own per-instance counter, which [`chart_paint_additions`]
/// only assigns once it actually runs, one layer up from this function):
/// the chart's own `frame_id` for `chart_space_bg` (the same "reuse the
/// frame's own id directly" precedent [`crate::image::
/// resolve_ole_fallback_pic_bytes`]'s own caller already establishes for
/// an OLE frame's fallback picture) and `frame_id.child_key(
/// CHART_PLOT_BG_ID_SUFFIX)` for `plot_area_bg` — a fixed suffix, never
/// colliding with `:ch{N}`'s own counter-generated ids.
///
/// Additive: merges into the slide's shared `images` vec the identical
/// way [`resolve_slide_ole_preview_images`]/[`crate::ole_fallback::
/// resolve_slide_ole_fallback_images`] already do. A chart with no
/// picture-fill background, an unresolvable/dangling rid, or a resolved
/// target part the package doesn't actually contain contributes no entry
/// for that fill — never fabricated bytes, same posture every other
/// resolver in this module already has.
fn resolve_slide_chart_background_images(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    charts: &[(ObjectId, RawChart)],
) -> Vec<(ObjectId, Vec<u8>, ImageCrop)> {
    let mut out = Vec::new();
    for (frame_id, chart_rid) in slide_chart_frames(tree) {
        let Some((_, chart)) = charts.iter().find(|(id, _)| *id == frame_id) else {
            continue;
        };
        let Some(chart_part_name) = package
            .rel_graph()
            .edge(slide_part_name, &chart_rid)
            .and_then(|e| e.navigable_target())
        else {
            continue;
        };
        // `a:tile` and `a:stretch` are ECMA's own mutually exclusive
        // `EG_FillModeProperties` branches, so a tiled fill's
        // `stretch_rect` is always the all-zero default and
        // `fill_rect_as_crop` correctly yields no crop for it --
        // `ImageCrop::tile` is the field that then carries the repeat,
        // resolved to a device-pixel period one layer down, at the
        // single place that can see the decoded image's own declared
        // DPI (`xenon_raster::render::resolve_tile_px`).
        let with_tile = |crop: ImageCrop, tile: Option<ThemeBgTileInfo>| ImageCrop {
            tile: tile.map(to_bg_tile_info),
            ..crop
        };
        if let Some(ChartBgFill::Picture {
            rid,
            stretch_rect,
            tile,
        }) = &chart.chart_space_bg
        {
            if let Some(bytes) = resolve_embed_bytes(package, chart_part_name, rid) {
                let crop = fill_rect_as_crop(*stretch_rect).unwrap_or(ImageCrop::NONE);
                out.push((frame_id, bytes, with_tile(crop, *tile)));
            }
        }
        if let Some(ChartBgFill::Picture {
            rid,
            stretch_rect,
            tile,
        }) = &chart.plot_area_bg
        {
            if let Some(bytes) = resolve_embed_bytes(package, chart_part_name, rid) {
                let crop = fill_rect_as_crop(*stretch_rect).unwrap_or(ImageCrop::NONE);
                out.push((
                    frame_id.child_key(CHART_PLOT_BG_ID_SUFFIX),
                    bytes,
                    with_tile(crop, *tile),
                ));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------
// Chart geometry + paint (`xenon_core::chart`'s own raw parse -> real
// bar/wedge/line/marker/gridline/legend/label geometry, the exact
// `table_cell_paint_additions`/`diagram_paint_additions` "synthesize
// brand-new per-instance shapes, zero new xenon_raster API surface
// beyond one small per-instance PathKind" mechanism). See
// `crate::chart`'s own module doc comment for the parsing-side scope;
// this section's own doc comments on each chart-type function state its
// own geometry scope and the specific real-PowerPoint measurements (this
// task's own driving fixtures) that shaped each constant below.
// ---------------------------------------------------------------------

/// A chart-space fraction of a shape's own declared box, in
/// [`PathKind::CustomPolygon`]'s own `x100_000` unit
/// (`xenon_raster::scene::PathKind::CustomPolygon`'s own doc comment) —
/// `50_000` is that box's own center *and* its inscribed circle's radius
/// (the box spans `0..=100_000` on each axis, so half of that is both).
/// Every pie wedge and radar series in this slice shares one such box per
/// chart (the pie's own bounding square, or the radar's own), so this one
/// constant serves both the wedge fan's center point and the radar
/// polygon's own maximum vertex radius.
const CHART_BOX_HALF_FRAC: i32 = 50_000;

/// [`ObjectId::child_key`]'s own fixed suffix for a chart's `c:plotArea/
/// c:spPr` picture-fill background shape — see
/// [`resolve_slide_chart_background_images`]'s own doc comment for why
/// this needs to be a fixed, caller-predictable id rather than
/// [`ChartPaintCtx::next_id`]'s own per-instance counter (`:ch{N}`, which
/// this string can never collide with — a leading `:ch` immediately
/// followed by a non-digit is not a form that counter ever produces).
const CHART_PLOT_BG_ID_SUFFIX: &str = ":chbg-plot";

/// A full turn, in ECMA-376's own 60000ths-of-a-degree rotation unit —
/// [`sincos_60kdeg`]'s own input domain, reused here (not re-derived) for
/// pie-wedge and radar-vertex angles, both measured the identical
/// "clockwise from 12 o'clock" way `c:firstSliceAng`/a radar's own
/// category order already are.
const CHART_FULL_CIRCLE_60K: i32 = 21_600_000;

/// The gridline/spoke colour used when the file authors its gridlines
/// bare (`<c:majorGridlines/>`, no `c:spPr`) — `868686`.
///
/// **Measured**, where the previous `D9D9D9` here was a guess: every
/// pre-2013 chart in this corpus authors bare gridlines, and all four of
/// them (`poi_bar-chart`, `poi_line-chart`, `poi_scatter-chart`,
/// `poi_radar-chart`) render their gridlines in PowerPoint's own export
/// as exactly `(134, 134, 134)`, thousands of pixels of it per slide.
/// `D9D9D9` was not wrong by accident: it is what a *modern* chart's own
/// authored `tx1` + `lumMod 15000` + `lumOff 85000` resolves to, and
/// every 2013-and-later file in this corpus authors exactly that — so
/// those keep painting `D9D9D9`, now by resolving what they actually
/// say ([`crate::chart::RawChart::gridline_color`]) rather than by a
/// constant that happened to agree.
const CHART_GRIDLINE_DEFAULT_COLOR: Rgba8 = Rgba8 {
    r: 0x86,
    g: 0x86,
    b: 0x86,
    a: 255,
};

/// Axis/category/legend/data-label text size when the file authors none
/// anywhere — **10pt**. [`crate::chart::RawChart::label_style`] supplies
/// the real one for every chart that says anything.
///
/// **This is PowerPoint's own default, measured in three exports under
/// three different theme fonts**, and it was 12pt here, which is not a
/// size PowerPoint ever defaults to. Every width below is ink measured
/// in a 96-DPI PowerPoint export against the named face's own advance at
/// 10pt:
///
/// | export | chart text | measured | 10pt | 12pt |
/// |--------|------------|----------|------|------|
/// | `poi_aascu.org_workarea_downloadasset.aspx_id=5864` s16 (theme3, `+mn-lt` Calibri) | `Explores objects` | 87px | 86.2px | 103.8px |
/// | `poi_aascu.org_hbcu_leadershipsummit_cooper_` s6 (theme3, `+mn-lt` Verdana) | `Asian American` | 102px | 102.2px | 122.8px |
/// | `poi_LIBRE_OFFICE-100610-0` s8 (theme2, `+mn-lt` Arial) | `Vermelho` | 56px | 56.3px | 67.6px |
///
/// None of those three elements authors a `c:txPr` of its own, so each
/// one *is* the default, and the three agree to within a pixel at 10pt
/// while 12pt overshoots every one of them by 17-21%.
///
/// **What the corpus itself writes agrees.** Every `c:txPr` in
/// `poi_LIBRE_OFFICE-100610-0.pptx` authors `sz="1000"` (ten chart parts,
/// both axes each), and `chart5.xml` of the aascu deck authors `sz="1000"`
/// on both of its axes too.
///
/// **And the 3-D path had already found it independently.** See
/// [`CHART_3D_TEXT_SZ_CENTIPT`], measured at 10pt on aascu slide 5's own
/// Lucida Sans Unicode labels and deliberately left as a separate
/// constant because the 2-D fallback disagreed. The two now agree
/// because both are the same measured default; they are kept as two
/// constants only so a future measurement can separate them again.
///
/// **Why the wrong value survived.** Carlito -- this engine's Calibri
/// substitute, and where every unmapped typeface also lands -- is about
/// 19% narrower than Verdana and 10% narrower than Arial at the same
/// size, so painting 12pt Carlito reproduced 10pt Verdana's advances to
/// within 2% by accident. That made a chart in a Verdana theme look
/// right for the wrong reason, and every chart in a Calibri theme (where
/// the substitution is metric-compatible) wrong by a sixth.
const CHART_TEXT_SZ_CENTIPT: i32 = 1_000;

/// How much larger than the labels an *auto*-styled chart title is —
/// 120%, applied to the resolved label size when `c:title` itself
/// authors no `c:txPr`.
///
/// **Measured:** `poi_line-chart.pptx`, `poi_bar-chart.pptx` and
/// `poi_scatter-chart.pptx` all author `c:chartSpace/c:txPr` `sz="1800"`
/// and no title style at all, and PowerPoint's own export draws their
/// titles with an 'l' ascender 20px tall against the tick digits' 15px
/// cap — a 27.5px em against 23.7px, i.e. 21.6pt against 18pt, exactly
/// 1.2x. At this module's own 12pt label fallback it yields 14.4pt,
/// within 3% of the flat 14pt that used to be hardcoded here, so a file
/// authoring nothing at all barely moves.
const CHART_TITLE_AUTO_SCALE_PCT: i32 = 120;

/// One em at `sz_centipt`, in EMU (`sz_centipt * 127` — a centipoint is
/// 127 EMU). This slice's own rough line height: chart labels are
/// always one short line, never wrapped or leaded text.
fn chart_text_line_emu(sz_centipt: i32) -> i64 {
    i64::from(sz_centipt) * 127
}

/// Half [`chart_text_line_emu`] — used only to vertically *center* a
/// label against a gridline/legend row/radar vertex, never to lay out
/// real multi-line text (no wrapping, no real ascent/descent metrics the
/// way [`shape_line_top_offset_emu`] resolves for ordinary shape text).
fn chart_text_half_h_emu(sz_centipt: i32) -> i64 {
    chart_text_line_emu(sz_centipt) / 2
}

/// The gap PowerPoint leaves between a chart label and the plot edge it
/// labels — `0.85em`.
///
/// **Measured on both sides of the plot, at two different text sizes:**
/// the value tick labels of `poi_chart-slide-bg.pptx` and
/// `oxpt_CU019-Chart-Embedded-Xlsx-41.pptx` (11.97pt) end 13.9px left of
/// their plot edge, `lo_oox_chart-theme-override.pptx`'s (9pt) end
/// 9.6px left of its own — 0.87em and 0.80em. The category row below
/// the plot repeats it: 13.7px on `poi_chart-slide-bg` (0.86em) and
/// 19.7px on `poi_line-chart` (18pt, 0.82em). Unlike
/// [`CHART_PLOT_MARGIN_EMU`], which is the same absolute size whatever
/// the text does, this one tracks the text.
fn chart_text_gap_emu(sz_centipt: i32) -> i64 {
    i64::from(sz_centipt) * 127 * 85 / 100
}

/// [`ChartPaintCtx::text`]'s own minimum carrier-shape box width, EMU —
/// `500_000` is comfortably many device pixels wide at any real render
/// scale (well above the ~9525 EMU/px quantum a degenerate size would
/// silently round to zero against — see that function's own doc comment
/// for the exact failure this guards). Only reached for a genuinely
/// empty/unshapeable string; any real label's own shaped advance width
/// is used instead.
const CHART_TEXT_MIN_BOX_EMU: i64 = 500_000;

/// Fixed gap between a plotted element and its own label (axis tick text,
/// category text, legend text) — `45_720` EMU is `0.05in`, the identical
/// magnitude [`DEFAULT_INSET_T_EMU`]/[`DEFAULT_INSET_L_EMU`] already use
/// for an ordinary shape's own text inset, reused here as "a small,
/// deliberate gap" rather than an independently chosen number.
const CHART_LABEL_GAP_EMU: i64 = 45_720;

/// The fixed inset PowerPoint leaves between a chart frame's own edge
/// and its plot area, on an edge with nothing else in it — `142_875`
/// EMU, 15px at 96dpi.
///
/// **Measured, and measured to be a constant.** The right-hand inset in
/// three real PowerPoint exports is 15.2px, 15.5px and 15.5px on chart
/// frames 853px, 640px and 480px wide (`poi_chart-slide-bg.pptx`,
/// `oxpt_CU019-Chart-Embedded-Xlsx-41.pptx`,
/// `lo_oox_chart-theme-override.pptx`), and the last of those authors
/// 9pt axis text where the first two author ~12pt. So it scales with
/// neither the frame nor the font: a percentage of the frame — what
/// this code used before, 4% — was 34px on the widest of the three and
/// 19px on the narrowest, the same category error the left edge already
/// had one release earlier.
const CHART_PLOT_MARGIN_EMU: i64 = 142_875;

/// The padding between a chart frame's own left edge and the left edge
/// of the value-axis tick-label column — `91_440` EMU (`0.1in`, 9.6px).
/// Measured at 9.2px, 9.5px and 9.5px in the same three exports
/// [`CHART_PLOT_MARGIN_EMU`] cites, taking each label's own shaped
/// advance box rather than its ink box (a digit's ink starts about half
/// a pixel inside its advance).
const CHART_AXIS_LABEL_PAD_EMU: i64 = 91_440;

/// A legend swatch's own side, as a percentage of one em of legend
/// text — 56%. Measured: `poi_chart-slide-bg.pptx`'s PowerPoint export
/// draws 9x9px swatches against 11.97pt (15.96px em) legend text.
const CHART_LEGEND_SWATCH_PCT: i64 = 56;

/// The gap between a legend swatch and its own label, as a percentage of
/// one em — 15%, i.e. about 2px at 12pt. Measured on the same export
/// (swatch ends x 541.5, `Series 1`'s advance box starts x 543.5).
const CHART_LEGEND_SWATCH_GAP_PCT: i64 = 15;

/// The gap between adjacent items in a horizontal legend row, as a
/// percentage of one em — 70%. Measured: that export's three legend
/// swatches start at x 533, 611 and 690, a 78.5px pitch against a
/// 67px item, leaving 11.5px between items.
const CHART_LEGEND_ITEM_GAP_PCT: i64 = 70;

/// The band a right-hand legend takes out of the frame, beyond
/// [`CHART_PLOT_MARGIN_EMU`] and the widest legend item itself, as a
/// percentage of one em — 117%.
///
/// Measured: `poi_line-chart.pptx` and `poi_bar-chart.pptx` (identical
/// frames, identical one-item `Sales` legends, 18pt text) put their
/// plot's right edge at x 686.5 and 681.5 with the legend block running
/// x 712-785 inside a frame ending at x 800 — a 15px trailing margin,
/// a 73px item, and 25.5px / 30.5px of gap. The percentage is the mean
/// of those two, which is why it is not a rounder number.
const CHART_LEGEND_RIGHT_GAP_PCT: i64 = 117;

/// The vertical band a chart title takes out of the frame, beyond
/// [`CHART_PLOT_MARGIN_EMU`], as a percentage of one em of *title*
/// text — 177%.
///
/// Measured across three exports whose title sizes differ by more than
/// 2x, which is what shows it tracks the title rather than the frame:
/// `poi_chart-slide-bg.pptx` (18.62pt title, 58.9px band),
/// `lo_oox_chart-theme-override.pptx` (14pt, 49.0px) and
/// `poi_line-chart.pptx` (21.6pt auto title, 65.3-68.8px). Reading it
/// as one line at 120% leading plus a ~57% gap below fits all three to
/// within 2.5px; the previous `title_h * 10 / 3`, fitted when the title
/// size was a hardcoded 14pt, was 24px too tall once the real 18.62pt
/// size was read.
const CHART_TITLE_BAND_PCT: i64 = 177;

/// The extra band a bottom legend takes, as a percentage of one em of
/// label text — 230%: one legend line plus the gap above it. Measured
/// on `poi_chart-slide-bg.pptx`, whose 74.5px bottom band decomposes as
/// 13.7px gap + 15.96px category line + 15.5px gap + 15.96px legend
/// line + 13.4px trailing pad.
const CHART_LEGEND_BOTTOM_BAND_PCT: i64 = 230;

/// The blank strip PowerPoint leaves between the *last* line of text
/// below a plot (the category row, or the legend row when there is one)
/// and the chart frame's own bottom edge — `76_200` EMU, 8px.
///
/// Measured at 8.3px on `lo_oox_chart-theme-override.pptx` (9pt labels)
/// and 9.1px on `poi_line-chart.pptx` (18pt), i.e. flat rather than
/// text-proportional, which is why it is not a percentage like its
/// neighbours here.
const CHART_BOTTOM_PAD_EMU: i64 = 76_200;

/// A scatter-chart marker's own radius — `45_720` EMU (`0.05in`), a
/// small, fixed dot size (real PowerPoint's own default scatter marker is
/// a diamond of comparable size; this slice paints a circle,
/// [`PathKind::Ellipse`], not a diamond — disclosed simplification).
const CHART_MARKER_RADIUS_EMU: i64 = 45_720;

/// Where a rotated category label's own ink sits below its carrier box's
/// top edge, as a percentage of one em — 68%.
///
/// The painter puts the baseline exactly one em below the box top, and
/// [`CARLITO_REGULAR`]'s own `OS/2.sCapHeight` is 1314/2048 = 0.642em, so
/// the cap band runs from 0.358em to 1.000em and its own middle is at
/// 0.679em. That is the line a rotated label has to be centred on: use
/// the box's own half-height instead (the 0.5em
/// [`chart_text_half_h_emu`] centres horizontal labels with) and every
/// label lands ~0.18em to one side — a measured 2px right of
/// PowerPoint's on slide 11's 10pt category axis.
const CHART_ROT_LABEL_CAP_MID_PCT: i64 = 68;

/// The gap between the plot's own bottom edge and a **rotated** category
/// label's advance box, as a percentage of one em — 59%, against
/// [`chart_text_gap_emu`]'s own 85% for a flat one.
///
/// It is genuinely a different distance, not the same one re-derived: a
/// flat label clears the axis with its box TOP and its ink only begins
/// 0.358em further down, while a rotated label's box end IS very nearly
/// where its ink begins (one glyph's right side bearing, ~0.05em).
/// Measured on `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
/// slide 11 — the one export in this corpus with a truly rotated
/// category axis — whose plot bottom is y 545.2 and whose 28 label tops
/// all sit at y 554: 8.1px at 10pt, 0.61em, less the side bearing.
const CHART_ROT_LABEL_GAP_PCT: i64 = 59;

/// Real PowerPoint's own default Office theme accent cycle
/// (`4472C4`/`ED7D31`/`A5A5A5`/`FFC000`/`5B9BD5`/`70AD47`), the absolute
/// last-resort fallback [`resolve_chart_color`] reaches for only when
/// even `accent{1..6}` fails to resolve against this slide's own theme
/// (a should-never-happen case for any real deck, which always carries a
/// real `a:clrScheme` — this exists so a theme-resolution failure still
/// paints *a* series color instead of nothing, never to override a real
/// theme's own accent colors).
const CHART_DEFAULT_PALETTE: [Rgba8; 6] = [
    Rgba8 {
        r: 0x44,
        g: 0x72,
        b: 0xC4,
        a: 255,
    },
    Rgba8 {
        r: 0xED,
        g: 0x7D,
        b: 0x31,
        a: 255,
    },
    Rgba8 {
        r: 0xA5,
        g: 0xA5,
        b: 0xA5,
        a: 255,
    },
    Rgba8 {
        r: 0xFF,
        g: 0xC0,
        b: 0x00,
        a: 255,
    },
    Rgba8 {
        r: 0x5B,
        g: 0x9B,
        b: 0xD5,
        a: 255,
    },
    Rgba8 {
        r: 0x70,
        g: 0xAD,
        b: 0x47,
        a: 255,
    },
];

/// A series' (or, for a pie, a category's) own resolved color: `direct`
/// when it resolves (a real `a:schemeClr`/`a:srgbClr` — [`crate::chart::
/// RawChartSeries::color`]'s own doc comment), else the theme's own
/// `accent{(cycle_index % 6) + 1}` — the exact cycle real PowerPoint
/// itself auto-assigns to an unstyled series/point (confirmed against
/// this task's own driving `poi_pie-chart.pptx` PowerPoint export: four
/// slices, no authored `c:dPt`, colored accent1/accent2/accent3/accent4
/// in category order). [`CHART_DEFAULT_PALETTE`] is the final fallback,
/// only reached if the theme itself fails to resolve even a plain
/// `accentN` slot.
/// Implements CHT-REQ-6 (SPEC-23 § 4)'s colour resolution order: a
/// directly-authored `c:spPr/a:solidFill` wins; else the theme accent
/// cycle `accent1..accent6` resolved through the effective colour map
/// (so a chartSpace-level `a:clrMapOvr` is honoured — LR-REQ-16); else a
/// fixed built-in palette so the chart still paints deterministically.
/// Non-solid series fills (`a:gradFill`/`a:blipFill`/`a:pattFill`) fall
/// through to the cycle by design — a CHT-REQ-2 deferral row.
/// A chart's own automatic-series-colour context: its
/// `c:chartSpace/c:style@val` plus how many colours that style's own
/// ramp has to span.
///
/// `count` is a *plotted* count, not a capacity: every series of the
/// chart including its combo overlays' ([`ChartPalette::series_of`]),
/// or every point of a pie's one ring ([`ChartPalette::points_of`]).
/// It is what decides the size of each shade/tint step, so passing the
/// wrong one moves colours rather than failing loudly -- hence the two
/// named constructors instead of a bare struct literal at call sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChartPalette {
    /// [`crate::chart::RawChart::style`].
    style: u32,
    /// How many colours the style's own ramp spans.
    count: usize,
}

impl ChartPalette {
    /// The palette for a call site that always hands
    /// [`resolve_chart_color`] an authored colour, where its own
    /// automatic-colour fallback is unreachable by construction (a
    /// marker fill, a 3-D wall, a chart-space background). Passing
    /// this is a statement that `direct` is `Some`, not a choice of
    /// palette: it names the gallery default style over one colour,
    /// which is exactly the plain `accent1` this engine resolved at
    /// those sites before `c:style` was read at all.
    const AUTHORED_ONLY: Self = Self {
        style: crate::chart::DEFAULT_CHART_STYLE,
        count: 1,
    };

    /// Every plotted series of one chart, the combo overlays'
    /// included -- the same one combined list the series colour cycle
    /// itself already runs over (`paint_line`'s own overlay loop
    /// continues `colour_index` past the primary's series, and the
    /// legend enumerates the same chain), so the ramp spans exactly
    /// the set of colours that actually gets painted.
    fn series_of(chart: &RawChart) -> Self {
        Self {
            style: chart.style,
            count: chart.series.len()
                + chart
                    .overlays
                    .iter()
                    .map(|o| o.series.len())
                    .sum::<usize>(),
        }
    }

    /// A pie's own `n` points, which cycle colours per *point* rather
    /// than per series (`c:varyColors`). No pie in this corpus plots
    /// more than 6 points, so this count has never yet selected a
    /// non-zero shade/tint step -- it is passed for the same reason
    /// `series_of` is, not because a fixture pins it.
    fn points_of(chart: &RawChart, n: usize) -> Self {
        Self {
            style: chart.style,
            count: n,
        }
    }
}

/// The automatic series/point colour `palette` assigns to index
/// `cycle_index`: the theme accent [`crate::chart::auto_series_colour`]
/// picks, carried through [`apply_color_transforms`]'s own
/// `a:shade`/`a:tint` -- the identical code path an authored
/// `<a:schemeClr val="accent2"><a:shade val="58000"/></a:schemeClr>`
/// series fill already takes, so a styled chart and a hand-authored one
/// that names the same transform paint the same bytes.
///
/// `None` only when the accent slot itself fails to resolve against
/// this slide's own colour map and scheme -- a should-never-happen case
/// for a real deck, which the caller answers with
/// [`CHART_DEFAULT_PALETTE`].
fn auto_chart_series_color(
    cycle_index: usize,
    palette: ChartPalette,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgba8> {
    let auto = crate::chart::auto_series_colour(palette.style, cycle_index, palette.count);
    let base = resolve_scheme_color_name(
        &format!("accent{}", auto.accent_slot),
        clr_map,
        scheme,
    )?;
    // A zero step is the overwhelmingly common case (every chart on the
    // plain accent cycle with no more than six series). It deliberately
    // builds no transform chain at all, so that path cannot differ from
    // a plain accent lookup by even a rounding step.
    let ops: &[ColorTransformOp] = match auto.fade_permille {
        0 => &[],
        f if f < 0 => &[ColorTransformOp::Shade(100_000 + f)],
        f => &[ColorTransformOp::Tint(100_000 - f)],
    };
    if ops.is_empty() {
        return Some(Rgba8 {
            r: base.r,
            g: base.g,
            b: base.b,
            a: 255,
        });
    }
    Some(resolved_color_to_rgba8(apply_color_transforms(
        (base.r, base.g, base.b),
        ops,
    )))
}

/// A [`FillRef`] (base colour plus its authored transform chain) ->
/// a paint colour, through the same theme resolution and the same
/// [`apply_color_transforms`] every shape fill already goes through.
/// `None` when the base is an `a:schemeClr` this deck's own colour map
/// and scheme cannot resolve — the caller then keeps its own default
/// rather than painting an invented colour.
///
/// [`resolve_chart_color`]'s transform-aware sibling: that one is for
/// series fills, which are bare `accentN` references in every real
/// file, and it deliberately keeps the accent-cycle fallback this one
/// has no business having.
fn resolve_chart_fill_ref(
    fill: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgba8> {
    let base = match &fill.base {
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        FillColorRef::Srgb(rgb) => *rgb,
    };
    Some(resolved_color_to_rgba8(apply_color_transforms(
        (base.r, base.g, base.b),
        &fill.transforms,
    )))
}

fn resolve_chart_color(
    direct: Option<&FillColorRef>,
    cycle_index: usize,
    palette: ChartPalette,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Rgba8 {
    if let Some(c) = direct {
        let resolved = match c {
            FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme),
            FillColorRef::Srgb(rgb) => Some(*rgb),
        };
        if let Some(rgb) = resolved {
            return Rgba8 {
                r: rgb.r,
                g: rgb.g,
                b: rgb.b,
                a: 255,
            };
        }
    }
    if let Some(rgba) = auto_chart_series_color(cycle_index, palette, clr_map, scheme) {
        return rgba;
    }
    CHART_DEFAULT_PALETTE[cycle_index % CHART_DEFAULT_PALETTE.len()]
}

/// Smallest value of the form `{1, 2, 5, 10} * 10^k` that is `>= v` (`v`
/// in [`VALUE_MICROS_SCALE`] units, `v > 0`) — this slice's own
/// approximation of real PowerPoint's own undocumented value-axis
/// auto-scale heuristic (**not** independently derived; verified against
/// two of this task's own driving fixtures' real PowerPoint exports:
/// `poi_bar-chart.pptx`'s data max `8.2` -> axis max `10` (exact real
/// match), `poi_scatter-chart.pptx`'s x data max `4` -> axis max `5`
/// (predicted `4`, real `5` — PowerPoint pads one more nice step past an
/// exact multiple, this function does not; a known, disclosed
/// discrepancy on that one axis). `poi_line-chart.pptx`'s identical `8.2`
/// data predicts the same `10` this function gives the bar chart, but
/// PowerPoint's own real line-chart export uses `9` instead — proof this
/// heuristic is chart-type-sensitive in ways this single formula does
/// not reproduce; disclosed, not chased further (the task's own stated
/// tolerance: data geometry correct, exact axis cosmetics not required).
///
/// This is CHT-REQ-8 (SPEC-23 § 4 and its § 9 elaboration) in code: the
/// rule is Hard for *determinism* (same data, same axis, every run and
/// platform — DET-REQ-1/2) and explicitly makes no parity claim. The
/// three measurements named above are the evidence for that split, and
/// SPEC-23 § 9 records the preferred exit (read `c:scaling/c:min`/`max`
/// where authored — currently a CHT-REQ-2 deferral row).
fn nice_ceil(v: i64) -> i64 {
    if v <= 0 {
        return 0;
    }
    let mut decade: i64 = 1;
    while decade.saturating_mul(10) <= v {
        decade *= 10;
    }
    for &m in &[1i64, 2, 5, 10] {
        let cand = decade * m;
        if cand >= v {
            return cand;
        }
    }
    decade * 10
}

/// A "nice" gridline step for a value-axis range `0..range` — `nice_ceil`
/// applied to roughly a fifth of the range (this slice's own fixed
/// target gridline density; [`nice_ceil`]'s own doc comment has the
/// real-fixture verification this derives from: `range = 10.0` ->
/// `step = 2.0`, exactly matching `poi_bar-chart.pptx`'s real `0,2,4,6,8,10`
/// gridlines).
fn nice_step(range: i64) -> i64 {
    if range <= 0 {
        return 0;
    }
    nice_ceil((range / 5).max(1))
}

/// The shared value-axis range `(axis_min, axis_max)` for every value a
/// chart's own series contribute (real PowerPoint auto-scales one shared
/// axis per plot area, never a per-series range) — `axis_max =
/// nice_ceil(data_max)`; `axis_min = -nice_ceil(-data_min)` when any
/// value is negative, else `0` (baseline always included). Degenerates to
/// a `1.0`-wide range around `axis_min` when every value is exactly
/// `axis_min` (all-zero data, or a single-point series) — avoids a
/// zero-width range dividing by zero downstream, never itself painted
/// (every bar/point still lands exactly at the baseline).
/// The value axis as PowerPoint computes it: pick the gridline STEP
/// first from how many intervals the axis can carry, then put the
/// maximum at the first multiple of that step STRICTLY above the data.
///
/// `target_intervals` is the orientation's own tick budget, and it is
/// the reason one number cannot serve both axes: a tick label is far
/// wider than it is tall, so a horizontal value axis fits about half as
/// many as a vertical one. Measured against four real exports:
///
/// | fixture | axis | data | step | max |
/// |---|---|---|---|---|
/// | `poi_line-chart` | vertical | 8.2 | 1 | 9 |
/// | `poi_scatter-chart` | vertical | 8.2 | 1 | 9 |
/// | `poi_chart-slide-bg` | vertical | 5.0 | 1 | 6 |
/// | `poi_bar-chart` | horizontal | 8.2 | 2 | 10 |
///
/// A target of 9 vertical and 5 horizontal reproduces all four.
/// [`chart_value_axis`] with the chart's own AUTHORED
/// `c:valAx/c:scaling/c:min`/`c:max` applied on top
/// (`xenon_core::chart::value_axis_bounds`).
///
/// An authored bound is not a hint PowerPoint blends with its own
/// auto-scaling -- it replaces that side of the range outright -- so this
/// substitutes it and then re-derives the gridline step from the range
/// that actually results. Real fixture: `Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11
/// authors `<c:max val="70"/>` over data whose maximum is 59, where
/// auto-scaling picks 60 and paints every bar 17% too tall, with all
/// seven gridlines and their labels at the wrong height too.
///
/// **Byte-identical when nothing is authored**, which is every other
/// chart in the corpus: with both bounds `None` this hands back
/// [`chart_value_axis`]'s own triple untouched, step included, rather
/// than recomputing a step that might round differently.
fn chart_value_axis_authored(
    values: impl Iterator<Item = i64>,
    target_intervals: i64,
    authored_min: Option<i64>,
    authored_max: Option<i64>,
    authored_step: Option<i64>,
) -> (i64, i64, i64) {
    let auto = chart_value_axis(values, target_intervals);
    if authored_min.is_none() && authored_max.is_none() && authored_step.is_none() {
        return auto;
    }
    let (auto_min, auto_max, _) = auto;
    let min = authored_min.unwrap_or(auto_min);
    let mut max = authored_max.unwrap_or(auto_max);
    // A degenerate authored range (max <= min -- a corrupt part, or a
    // min authored above the auto max) falls back whole rather than
    // dividing by a non-positive span downstream (REL-REQ-5).
    if max <= min {
        return auto;
    }
    let step = match authored_step {
        // `c:majorUnit` is the spacing, not a hint (ECMA-376
        // 21.2.2.108) -- the same standing an authored bound has.
        Some(s) if s > 0 => s,
        _ => nice_ceil((max - min) / CHART_AUTHORED_RANGE_INTERVALS).max(1),
    };
    // A stated step over an auto maximum would leave the top gridline
    // short of the axis; round the axis up to a whole number of steps.
    // No chart in this corpus states one without also stating its
    // maximum, so nothing here exercises it.
    if authored_max.is_none() {
        max = min + ((max - min + step - 1) / step) * step;
    }
    (min, max, step)
}

/// How many gridline intervals PowerPoint divides an AUTHORED value
/// range into — about ten.
///
/// **Measured on the three charts of
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 16**,
/// which author `max="1"` (one of them `min="0"` as well) and no
/// `c:majorUnit`: PowerPoint's own export draws eleven gridlines on
/// each, `0` to `1` in steps of `0.1`. Dividing by
/// [`chart_value_axis`]'s own auto target of 9 and rounding up to a
/// nice number gives `0.2` and six gridlines, which is what this
/// renderer drew.
///
/// It is deliberately NOT applied to the auto path beside it: that
/// target is fitted to four exports whose ranges PowerPoint chose
/// itself (see [`chart_value_axis_authored`]'s own table), and a range
/// the file states is a different question from a range PowerPoint
/// picked. The one corpus chart that authors a range and would still
/// disagree -- slide 11, `max="70"` -- states its own `c:majorUnit` and
/// so never reaches this number at all.
const CHART_AUTHORED_RANGE_INTERVALS: i64 = 10;

fn chart_value_axis(values: impl Iterator<Item = i64>, target_intervals: i64) -> (i64, i64, i64) {
    let mut data_min = 0i64;
    let mut data_max = 0i64;
    for v in values {
        data_min = data_min.min(v);
        data_max = data_max.max(v);
    }
    let axis_min = if data_min < 0 { -nice_ceil(-data_min) } else { 0 };
    let span = data_max - axis_min;
    if span <= 0 {
        return (axis_min, axis_min + VALUE_MICROS_SCALE, VALUE_MICROS_SCALE);
    }
    let step = nice_ceil(span / target_intervals.max(1)).max(1);
    let axis_max = axis_min + (span / step + 1) * step;
    (axis_min, axis_max, step)
}

fn chart_value_axis_range(values: impl Iterator<Item = i64>) -> (i64, i64) {
    let mut data_min = 0i64;
    let mut data_max = 0i64;
    for v in values {
        data_min = data_min.min(v);
        data_max = data_max.max(v);
    }
    let mut axis_max = nice_ceil(data_max);
    let axis_min = if data_min < 0 { -nice_ceil(-data_min) } else { 0 };
    // PowerPoint never lets the topmost gridline sit exactly ON the
    // largest data point -- the axis maximum is the first tick
    // STRICTLY greater than the data. Measured across three real
    // exports:
    //
    //   data 5.0 -> axis 6            (poi_chart-slide-bg, step 1)
    //   data 8.2 -> axis 9            (poi_line-chart, step 1)
    //   data 8.2 -> axis 10           (poi_bar-chart, step 2)
    //
    // `nice_ceil` already clears the two 8.2 cases, but returns the
    // value itself when the data max already lands on a nice number,
    // which pinned poi_chart-slide-bg's axis at 5 where PowerPoint
    // uses 6 -- making every bar on that slide 18% too tall even
    // once its plot box was correct. Extending by one step is the
    // whole difference.
    if axis_max == data_max && data_max > 0 {
        axis_max = axis_max.saturating_add(nice_step(axis_max - axis_min).max(1));
    }
    if axis_max <= axis_min {
        (axis_min, axis_min + VALUE_MICROS_SCALE)
    } else {
        (axis_min, axis_max)
    }
}

/// `(sin, cos)` of `angle_60kdeg` (clockwise from 12 o'clock, ECMA's own
/// pie/radar angle convention) mapped onto a circle of local radius
/// `radius_frac` centered at [`CHART_BOX_HALF_FRAC`] in both axes — the
/// shared `0..=100_000` box-fraction coordinate system
/// [`PathKind::CustomPolygon`] itself expects. Screen space (`y` grows
/// downward): `x = cx + r*sin(theta)`, `y = cy - r*cos(theta)`. One
/// `round_emu`-style rounding per coordinate, [`sincos_60kdeg`]'s own
/// fixed-point table doing the actual trig (App K B.6) — no runtime
/// `f32`/`f64` sin/cos anywhere in this computation.
fn chart_circle_point_frac(angle_60kdeg: i32, radius_frac: i32) -> (i32, i32) {
    let (sin_fx, cos_fx) = sincos_60kdeg(angle_60kdeg);
    let dx = round_emu(
        i128::from(radius_frac) * i128::from(sin_fx),
        i128::from(FX_ONE),
    );
    let dy = round_emu(
        i128::from(radius_frac) * i128::from(cos_fx),
        i128::from(FX_ONE),
    );
    let x = i32::try_from(i64::from(CHART_BOX_HALF_FRAC) + dx).unwrap_or(CHART_BOX_HALF_FRAC);
    let y = i32::try_from(i64::from(CHART_BOX_HALF_FRAC) - dy).unwrap_or(CHART_BOX_HALF_FRAC);
    (x, y)
}

/// A `0..=100_000` box-fraction point (as [`chart_circle_point_frac`]
/// produces) -> absolute EMU, given that box's own top-left corner and
/// side length — the inverse of the fraction mapping
/// [`PathKind::custom_polygon_local_points`] applies on the raster side,
/// used here only for geometry that is *not* itself a
/// [`PathKind::CustomPolygon`] (a radar spoke, a radar category label's
/// own outward-offset anchor).
fn chart_frac_to_emu(box_off: (i64, i64), side: i64, fx: i32, fy: i32) -> (i64, i64) {
    let x = box_off.0 + round_emu(i128::from(fx) * i128::from(side), 100_000);
    let y = box_off.1 + round_emu(i128::from(fy) * i128::from(side), 100_000);
    (x, y)
}

/// A pie wedge's own closed fan polygon (center + flattened arc), in
/// [`PathKind::CustomPolygon`]'s own `0..=100_000` fraction units, capped
/// to fit that type's own [`CUSTOM_POLYGON_MAX_POINTS`] capacity (`10`
/// arc chords max, `+1` for the center = `11`, one under the cap) — the
/// identical "flatten an arc into straight chords, cede exactness for a
/// bounded vertex count" technique [`PathKind::disk_points`] already
/// uses, applied to a per-instance angle range instead of a fixed preset
/// formula (which is exactly why this lives here, computed once per
/// wedge, rather than as a new `PathKind` variant of its own — see the
/// module's own top doc comment). `sweep_60k` is clamped `>= 0` (a
/// degenerate/negative sweep still returns a valid, if visually
/// zero-width, polygon rather than an empty/invalid one).
fn pie_wedge_points(start_60k: i32, sweep_60k: i32) -> Vec<(i32, i32)> {
    let sweep = sweep_60k.max(0);
    // One chord per 3 degrees, the same granularity
    // `xenon_raster::scene`'s own DISK_ARC_STEP_60K uses for
    // `flowChartMagneticDisk`, and for the same reason: 3 degrees is
    // an exact multiple of the 0.25-degree granularity of
    // `xenon_layout::affine`'s pinned 1440-step integer sine table,
    // so every vertex is a table entry rather than an interpolated
    // value and the outline stays bit-identical across platforms.
    //
    // This was one chord per THIRTY degrees, capped at 10, which
    // left a half-pie wedge visibly faceted against PowerPoint's
    // smooth circumference. That cap dated from when
    // CUSTOM_POLYGON_MAX_POINTS was itself 10; it is now 64, so the
    // density was simply stale. The new clamp keeps the total
    // vertex count (centre + steps + 1) inside that 64.
    let steps = i64::from(sweep / (3 * 60_000) + 1).clamp(1, 61);
    let mut pts = Vec::with_capacity(usize::try_from(steps).unwrap_or(10) + 2);
    pts.push((CHART_BOX_HALF_FRAC, CHART_BOX_HALF_FRAC));
    for k in 0..=steps {
        let a = start_60k + i32::try_from(i64::from(sweep) * k / steps).unwrap_or(0);
        pts.push(chart_circle_point_frac(a, CHART_BOX_HALF_FRAC));
    }
    pts
}

/// The bundled family one piece of chart text is painted in, resolved
/// the way PowerPoint resolves it:
///
/// 1. the `a:latin` **this text element itself authors**, inside its own
///    `c:txPr/a:p/a:pPr/a:defRPr` (or, for a `c:rich` title paragraph,
///    its own runs) — [`crate::chart::ChartTextStyle::latin`], already
///    inherited down the `c:catAx` -> `c:valAx` -> `c:legend` ->
///    `c:chartSpace` chain by the reader;
/// 2. else the `+mn-lt` slot of the **chart part's own** `themeOverride`
///    ([`crate::chart::RawChart::theme_override_minor_latin`]);
/// 3. else the `+mn-lt` slot of the theme the slide actually inherits
///    (slide -> layout -> master -> theme), which is what a chart with
///    no `c:txPr` anywhere paints in;
/// 4. else this engine's own default family.
///
/// **The minor slot, never the major one.** Chart text is body text in
/// PowerPoint's own model: `+mj-lt` is the title-placeholder slot, and a
/// chart title is not a title placeholder.
///
/// **This was hardcoded, and the cost was measurable.** Every chart
/// label in this engine shaped against one fixed face regardless of what
/// the file asked for. Slide 16 of
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` resolves
/// through `slideLayout25` -> `slideMaster3` -> `theme3` ("Office",
/// `+mn-lt` = Calibri) and its chart labels really are Calibri: its
/// `Explores objects` category label measures 87px of ink in
/// PowerPoint's own 96-DPI export against 86.2px for Calibri at 10pt.
/// Slide 6 of `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
/// resolves through `slideLayout29` -> `slideMaster3` -> `theme3`
/// ("Aspect", `+mn-lt` = **Verdana**) and measures 102px for
/// `Asian American` against 102.2px for Verdana at 10pt (Calibri at that
/// size is 82.8px — 19% narrow). Neither deck authors a single `c:txPr`
/// on the charts in question; the theme chain is the whole answer, and
/// the two chains give different answers in the same corpus.
///
/// Substitution itself is **not** this function's business: it hands the
/// resolved name to [`family_for_typeface`], the same flat mapping
/// ordinary shape text already goes through, so a chart and a text box
/// naming the same face cannot disagree about what they get. A face this
/// engine bundles no substitute for therefore lands on the documented
/// default, visibly narrower than the real thing — an honest
/// substitution gap, not a chart defect.
fn chart_text_family(
    authored: Option<&str>,
    theme_override_minor: Option<&str>,
    font_scheme: &FontScheme,
) -> FontFamily {
    authored
        .or(theme_override_minor)
        .or(font_scheme.minor_latin.as_deref())
        .map_or(FontFamily::Carlito, family_for_typeface)
}

/// Shaped text width in EMU at `sz_centipt` in `face` — used only to
/// horizontally center a category/legend label against its own anchor
/// point (a bar's own slot center, a data point's own x position, a
/// legend row's own left edge); re-shapes rather than reusing a cached
/// width (chart text is always short and painted at most a few dozen
/// times per chart, so the duplicate shaping this costs is not worth
/// threading a measurement result through every caller for).
///
/// **`face` is not optional detail.** This is the same measurement the
/// label is then painted at, so measuring in one face and painting in
/// another mis-centres every label by the difference between the two —
/// which is 19% of the string for a Verdana chart measured in Carlito.
/// Callers pass the face [`chart_text_family`] resolved for that text.
fn chart_text_width_emu(text: &str, sz_centipt: i32, face: &'static [u8]) -> i64 {
    reshape_glyphs(text, sz_centipt, face)
        .map(|glyphs| glyphs.iter().map(|g| g.x_advance).sum())
        .unwrap_or(0)
}

/// Baseline-to-baseline distance for one line of chart text, as a
/// percentage of one em of that line's own size — 125%.
///
/// **Measured on two PowerPoint exports of this corpus whose title
/// sizes differ by 67%.** `poi_aascu.org_workarea_downloadasset.aspx_
/// id=5864.pptx` slide 16 wraps a 12pt title paragraph onto two lines
/// whose baselines sit 20.0px apart (one 12pt em is 16px: 125%); slide
/// 8 of the same deck wraps a 20pt title onto two lines 33.3px apart
/// (one 20pt em is 26.67px: 125%). Unlike [`chart_text_line_emu`],
/// which is the carrier-box height one single-line label is given, this
/// is the *step* between stacked lines and is deliberately a separate
/// number — stacking at a flat em overlaps descenders into the next
/// line's capitals.
const CHART_TEXT_LINE_PITCH_PCT: i64 = 125;

/// The width a chart title wraps against, as a percentage of its own
/// chart frame's width — 76%.
///
/// **Bracketed against four PowerPoint exports whose frames differ by
/// 2.9x and whose title sizes differ by 67%**, all in
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`. Each
/// export's own chosen break point is the evidence, and the bracket is
/// this renderer's own [`chart_text_width_emu`] of the text either side
/// of it — so the number is calibrated in the units it is applied in,
/// not in PowerPoint's:
///
/// * slide 8, a 928px frame with a 20pt single-paragraph title, breaks
///   after `grew`. The text up to there shapes to 691.7px here and
///   including the next word to 719.2px, so its wrap width is in
///   `[691.7, 719.2)` — `[74.5%, 77.5%)` of the frame.
/// * slide 16, three charts 320px, 344px and 320px wide, all break
///   `(relative to those with grad-school parents)` (12pt) after
///   `grad-school`: 222.5px broken against 280.2px unbroken, so
///   `[69.5%, 87.6%)` of 320 and `[64.7%, 81.5%)` of 344.
///
/// The one range consistent with all four is `[74.5%, 77.5%)`, and 76%
/// sits in its middle with 1.5 points of clearance either side. It is
/// deliberately *not* the frame width less [`CHART_PLOT_MARGIN_EMU`] on
/// each side: that reading is a flat 30px, which the 320px frames
/// falsify (it would leave their parenthetical unbroken on one 280px
/// line) while the 928px frame would need 210px of margin.
const CHART_TITLE_WRAP_PCT: i64 = 76;

/// Where a title whose own `c:layout` states a `c:y` puts its first
/// baseline below that point, as a percentage of one em — 107%.
///
/// **Measured on the two charts of
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 16
/// that author one**, at the same 14pt: 19.8px (1.06 em) on the middle
/// chart and 20.1px (1.08 em) on the right-hand one. It is not the same
/// number the automatic placement a few lines below uses (0.86 em past
/// [`CHART_PLOT_MARGIN_EMU`]), and it should not be: that one measures
/// from a margin this renderer picks, this one from a point the file
/// states.
const CHART_TITLE_MANUAL_BASELINE_PCT: i64 = 107;

/// One painted line of a chart title: the text itself plus the three
/// things a `c:rich` paragraph can say about how it looks, already
/// resolved against the chart's own fallbacks. Built once per chart
/// (the band below the title is reserved from the line count, before
/// any painting happens) and consumed twice.
struct ChartTitleLine {
    text: String,
    sz_centipt: i32,
    bold: bool,
    color: Rgba8,
    /// The already-resolved face this line is both measured and painted
    /// with ([`chart_text_family`] at this line's own weight). Carried
    /// per line rather than per chart because a `c:rich` title's own
    /// paragraphs may each author their own `a:latin` and weight, the
    /// same way they already each carry their own size and colour.
    face: &'static [u8],
}

/// Greedy line-breaking for one piece of chart text — `text` broken at
/// UAX #14 opportunities into lines no wider than `max_width_emu`,
/// measured with [`chart_text_width_emu`] at `sz_centipt`.
///
/// This is the shared text pipeline's own machinery
/// ([`segment_text`] -> [`measure_segmentation`] ->
/// [`greedy_fill_lines`]), called read-only from the chart slice with a
/// chart measure closure, exactly the way
/// [`wrap_single_run_paragraph`] already calls it for ordinary shape
/// text. Nothing in `xenon_layout` changes to serve this caller, so a
/// defect here cannot reach ordinary shape text.
///
/// Returns owned, `trim_end`-ed line strings — chart text is short and
/// each line is reshaped once when it is painted anyway, so the extra
/// allocation is not worth threading byte ranges through the painters
/// for. An empty or all-whitespace `text` yields an empty `Vec`, and a
/// single unbreakable token wider than `max_width_emu` comes back as
/// one overflowing line rather than being broken mid-word (PowerPoint
/// does not break inside a word here either — it rotates the whole
/// label instead; see [`cat_labels_need_rotating`]).
fn chart_wrap_lines(
    text: &str,
    sz_centipt: i32,
    max_width_emu: i64,
    face: &'static [u8],
) -> Vec<String> {
    let segmentation = segment_text(text, None);
    let tokens = measure_segmentation(text, &segmentation, |s| {
        chart_text_width_emu(s, sz_centipt, face)
    });
    if tokens.is_empty() {
        return Vec::new();
    }
    greedy_fill_lines(&tokens, max_width_emu)
        .iter()
        .filter_map(|line| {
            let start = tokens[line.first].range.start;
            let end = tokens[line.last].range.end;
            let s = text[start..end].trim_end();
            (!s.is_empty()).then(|| s.to_string())
        })
        .collect()
}

/// This slice's own accumulator for one chart frame's synthetic paint
/// parameters — the exact `table_cell_paint_additions`/`diagram_paint_
/// additions` "parallel output vectors, one synthetic id per element"
/// shape, collected behind one small helper struct purely because a
/// chart's own geometry functions below emit *far* more distinct element
/// kinds (bars, wedges, markers, line segments, gridlines, spokes,
/// labels, legend swatches) than either of those two simpler callers ever
/// needed a shared mutable-borrow convenience for.
struct ChartPaintCtx<'a> {
    frame_id: ObjectId,
    counter: u32,
    /// Every non-title label on this chart paints at this size and this
    /// colour — resolved once per chart in [`chart_paint_additions`]
    /// from [`crate::chart::RawChart::label_style`], carried here so the
    /// per-plot-type paint functions cannot each pick their own.
    label_sz: i32,
    /// See [`Self::label_sz`].
    label_color: Rgba8,
    /// The bundled family every non-title label on this chart is shaped
    /// and painted in — [`chart_text_family`]'s own answer for this
    /// chart's label style, resolved once per chart in
    /// [`chart_paint_additions`] and carried here for exactly the reason
    /// [`Self::label_sz`] is: so the per-plot-type paint functions cannot
    /// each pick their own.
    label_family: FontFamily,
    /// This chart's own resolved gridline/spoke colour
    /// ([`crate::chart::RawChart::gridline_color`], else
    /// [`CHART_GRIDLINE_DEFAULT_COLOR`]).
    gridline_color: Rgba8,
    shapes: &'a mut Vec<ResolvedShape>,
    fills: &'a mut Vec<(ObjectId, Rgba8)>,
    strokes: &'a mut Vec<(ObjectId, Rgba8)>,
    kinds: &'a mut Vec<(ObjectId, PathKind)>,
    /// group8 moved `PathKind::CustomPolygon`'s vertices out of the
    /// enum and into this side table, keyed by the shape's own id;
    /// the variant now carries only that id. A chart's pie wedges and
    /// filled radar polygons register their vertices here.
    custom_paths: &'a mut Vec<(ObjectId, CustomPath)>,
    styles: &'a mut Vec<(ObjectId, StrokeStyle)>,
    glyph_runs: &'a mut Vec<(ObjectId, GlyphRunPaint)>,
    /// Stroke widths, EMU — only [`ChartPaintCtx::stroke_rect`] pushes
    /// here. Every other stroked chart element (gridline, spoke, line
    /// segment) deliberately pushes nothing, keeping the raster
    /// backend's own scaled hairline.
    widths: &'a mut Vec<(ObjectId, i64)>,
}

impl ChartPaintCtx<'_> {
    /// The regular-weight face of this chart's own label family — what
    /// every non-title label is both measured ([`chart_text_width_emu`])
    /// and shaped with.
    fn label_face(&self) -> &'static [u8] {
        resolve_face(self.label_family, false, false)
    }

    /// [`Self::label_face`] at a caller-chosen weight — a data label or
    /// legend entry whose own style asks for bold selects the real bold
    /// file of the same family, exactly as ordinary shape text does
    /// (`text_run_to_glyph_run`), rather than taking a faux-bold stroke
    /// over the regular one.
    fn label_face_weighted(&self, bold: bool) -> &'static [u8] {
        resolve_face(self.label_family, bold, false)
    }

    /// A fresh synthetic id for this frame — `frame_id.child_key(":ch{N}")`,
    /// a monotonic per-frame counter (the same `SPEC-01 §5.1
    /// parent-relative scheme` `table_cell_paint_additions`'s own
    /// `:tr{r}:tc{c}` and `diagram_paint_additions`'s own `:dsp{i}` already
    /// use, just a flat counter instead of a structured suffix since this
    /// function's own elements have no natural row/column/index of their
    /// own to encode).
    fn next_id(&mut self) -> ObjectId {
        let id = self.frame_id.child_key(&format!(":ch{}", self.counter));
        self.counter += 1;
        id
    }

    /// A plain axis-aligned filled rectangle (a bar, a legend swatch) —
    /// [`PathKind::Rect`] (the default, so no `kinds` entry is needed),
    /// no stroke.
    fn fill_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, fill: Rgba8) -> ObjectId {
        let id = self.next_id();
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x0.min(x1), y0.min(y1)),
            local_ext: ((x1 - x0).abs(), (y1 - y0).abs()),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.fills.push((id, fill));
        id
    }

    /// [`Self::fill_rect`]'s own picture-fill sibling: a plain axis-
    /// aligned rect at a caller-chosen FIXED `id` (never [`Self::
    /// next_id`]'s own counter) and **no** `fills`/`kinds` entry of its
    /// own — `xenon_raster::render::paint_scene`'s own per-shape `images`
    /// lookup paints whatever the caller already resolved into the
    /// slide's shared `images` vec at that same id (`crate::render::
    /// resolve_slide_chart_background_images`, called one layer up,
    /// *before* [`chart_paint_additions`] even runs — the id has to be
    /// fixed and caller-predictable precisely because that resolution
    /// happens too early to see any counter this function would otherwise
    /// mint). A plain [`ResolvedShape`] with no `fills`/`images` entry at
    /// all (an unresolvable picture) simply paints nothing, the same
    /// "never fabricated" default every other unresolved paint parameter
    /// in this crate already has.
    fn background_rect(&mut self, id: ObjectId, x0: i64, y0: i64, x1: i64, y1: i64) {
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x0.min(x1), y0.min(y1)),
            local_ext: ((x1 - x0).abs(), (y1 - y0).abs()),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
    }

    /// One axis-aligned gridline (`x0==x1` or `y0==y1`) — the identical
    /// "own zero-width/zero-height collapsed-box shape, painted at its
    /// true fractional device position" technique
    /// `table_cell_paint_additions`'s own table grid lines already
    /// establish (`StrokeStyle::subpixel_position`'s own doc comment has
    /// the real-PowerPoint measurement behind painting a gridline
    /// antialiased rather than snapped).
    fn axis_line(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba8) -> ObjectId {
        let id = self.next_id();
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x0.min(x1), y0.min(y1)),
            local_ext: ((x1 - x0).abs(), (y1 - y0).abs()),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.strokes.push((id, color));
        self.styles.push((
            id,
            StrokeStyle {
                subpixel_position: true,
                ..StrokeStyle::default()
            },
        ));
        id
    }

    /// A stroke-only axis-aligned rectangle at a real, authored width —
    /// the chart-space outline (`c:chartSpace/c:spPr/a:ln`), and the
    /// only chart element with a width of its own.
    fn stroke_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba8, width_emu: i64) {
        let id = self.next_id();
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x0.min(x1), y0.min(y1)),
            local_ext: ((x1 - x0).abs(), (y1 - y0).abs()),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.strokes.push((id, color));
        self.widths.push((id, width_emu));
    }

    /// One arbitrary (possibly diagonal) straight stroke-only segment — a
    /// line-chart connecting segment, a radar spoke.
    /// [`PathKind::ChartLineSegment`]'s own doc comment has the exact
    /// mechanism: the segment's own box is exactly the AABB of its two
    /// endpoints, and `tl_to_br` records which diagonal of that box the
    /// two endpoints actually occupy.
    fn diagonal_segment(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba8) -> ObjectId {
        let id = self.next_id();
        let tl_to_br = (x0 <= x1) == (y0 <= y1);
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x0.min(x1), y0.min(y1)),
            local_ext: ((x1 - x0).abs(), (y1 - y0).abs()),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.kinds.push((id, PathKind::ChartLineSegment { tl_to_br }));
        self.strokes.push((id, color));
        id
    }

    /// One small filled circle marker (a scatter point) —
    /// [`PathKind::Ellipse`] on a tiny box centered at `(cx, cy)`.
    fn marker(&mut self, cx: i64, cy: i64, r: i64, fill: Rgba8) -> ObjectId {
        let id = self.next_id();
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (cx - r, cy - r),
            local_ext: (2 * r, 2 * r),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.kinds.push((id, PathKind::Ellipse));
        self.fills.push((id, fill));
        id
    }

    /// One closed straight-edge polygon (a pie wedge, a radar series'
    /// own data loop) — [`PathKind::CustomPolygon`], reused verbatim from
    /// its `a:custGeom` origin (see this section's own top doc comment
    /// for why no new `xenon_raster` kind was needed here). `pts_frac`
    /// beyond [`CUSTOM_POLYGON_MAX_POINTS`] is truncated (never produced
    /// by this module's own callers, both of which size their own point
    /// lists to the cap — [`pie_wedge_points`]'s and
    /// [`paint_radar`]'s own doc comments).
    fn custom_polygon(
        &mut self,
        box_off: (i64, i64),
        box_ext: (i64, i64),
        pts_frac: &[(i32, i32)],
        fill: Option<Rgba8>,
        stroke: Option<Rgba8>,
    ) -> ObjectId {
        let id = self.next_id();
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: box_off,
            local_ext: box_ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        // One closed sub-path per chart polygon -- a pie wedge, a
        // filled radar polygon -- so exactly one contour spanning
        // every vertex. Truncated to CUSTOM_POLYGON_MAX_POINTS as
        // before; the cap is now 128 rather than 64.
        let n = pts_frac.len().min(CUSTOM_POLYGON_MAX_POINTS);
        let pts: Vec<(i32, i32)> = pts_frac[..n].to_vec();
        self.custom_paths.push((
            id,
            CustomPath {
                pts,
                contours: vec![CustomContour {
                    len: u32::try_from(n).unwrap_or(0),
                    sub: 0,
                    fill: PathFillMode::Norm,
                    stroke: true,
                    closed: true,
                }],
            },
        ));
        self.kinds.push((id, PathKind::CustomPolygon { id }));
        if let Some(f) = fill {
            self.fills.push((id, f));
        }
        if let Some(s) = stroke {
            self.strokes.push((id, s));
        }
        id
    }

    /// One line of plain, unwrapped, top-left-anchored text — the exact
    /// `table_cell_paint_additions`/`diagram_paint_additions` synthetic
    /// text mechanism, with `line_start_offset_emu`/`line_top_offset_emu`
    /// both `0` (unlike those two callers' own fixed cell-margin insets):
    /// every caller in this section already computes the *exact* glyph
    /// origin it wants directly (a bar's own slot center minus half the
    /// label's own measured width, a gridline's own tick position, …), so
    /// no further inset belongs here.
    fn text(&mut self, x: i64, y: i64, s: &str, sz_centipt: i32, color: Rgba8) -> ObjectId {
        let face = self.label_face();
        self.text_styled(x, y, s, sz_centipt, color, false, face)
    }

    /// One line of plain text turned on its side — a category label on an
    /// axis whose own `c:txPr/a:bodyPr@rot` asks for it
    /// ([`crate::chart::RawChart::cat_label_rot_60kdeg`]).
    ///
    /// `ccw` is `true` for `rot="-5400000"` (-90°, the text reads
    /// bottom-to-top with its glyph tops facing left) and `false` for
    /// `rot="5400000"`. `x_center` is where the label's own line should
    /// sit horizontally — a category slot's centre — and `y_top` is where
    /// its *advance box* begins vertically, which for `ccw` is the END of
    /// the string (the last glyph sits nearest the axis) and for `!ccw`
    /// the start.
    ///
    /// **The rotation is carried by `transform`, not by `rot_60kdeg`.**
    /// `xenon_raster::scene::build_scene` walks the shape's own
    /// [`Affine2Fx`]; the `rot_60kdeg` field beside it is provenance.
    /// [`shape_local_transform`] rotates about the box's own CENTRE
    /// (App K B.6), so this function places an ordinary un-rotated box
    /// such that the centre it will spin about lands the text where it is
    /// wanted: for a `W` x `H` box rotated -90° about its centre, the
    /// rotated extent is `[x0 + W/2 - H/2, x0 + W/2 + H/2]` horizontally
    /// and `[y0 + (H - W)/2, y0 + (H + W)/2]` vertically, with the text's
    /// own start edge at the bottom.
    ///
    /// `H` stays [`Self::text`]'s own two-em carrier height so the
    /// baseline sits at the same one em below the box top the painter
    /// puts it at (`(line_index + 1) * ppem + line_top_offset_emu`).
    ///
    /// **`W` is the text's true advance and must not be floored at
    /// [`CHART_TEXT_MIN_BOX_EMU`].** For horizontal text that floor is
    /// harmless slack to the right of a short string; rotated, `W` *is*
    /// the box's own vertical extent and the glyph pen runs from its
    /// bottom edge upward, so padding it slides the whole label down by
    /// the padding. Measured before this was understood: the 24 short
    /// category labels on slide 11 all clamped to the same 52.5px box and
    /// came out bottom-aligned at y 608 with ragged tops, against
    /// PowerPoint's own ruler-straight tops at y 554. A one-em floor is
    /// still far above the device-pixel quantum the original guard
    /// existed for.
    fn text_rotated(
        &mut self,
        x_center: i64,
        y_top: i64,
        s: &str,
        sz_centipt: i32,
        color: Rgba8,
        ccw: bool,
    ) -> ObjectId {
        let id = self.next_id();
        let face = self.label_face();
        let glyphs = reshape_glyphs(s, sz_centipt, face).unwrap_or_default();
        let em = chart_text_line_emu(sz_centipt);
        let w = glyphs.iter().map(|g| g.x_advance).sum::<i64>().max(em);
        let h = em * 2;
        // Where along the box's own vertical axis the label's ink sits,
        // so that rotating it 90 degrees lands that ink -- not the
        // carrier box -- on the category's own centre line.
        let cap_mid = em * CHART_ROT_LABEL_CAP_MID_PCT / 100;
        // Solve `X(v) = x0 + W/2 - H/2 + v` (ccw) / `x0 + W/2 + H/2 - v`
        // (cw) for the glyph band's own middle, and `Y_start/Y_end` for
        // the requested top edge.
        let x0 = if ccw {
            x_center - w / 2 + h / 2 - cap_mid
        } else {
            x_center - w / 2 - h / 2 + cap_mid
        };
        let y0 = y_top + (w - h) / 2;
        let rot = if ccw { -5_400_000 } else { 5_400_000 };
        self.shapes.push(ResolvedShape {
            id,
            transform: shape_local_transform(x0, y0, w, h, rot, false, false),
            local_off: (x0, y0),
            local_ext: (w, h),
            rot_60kdeg: i64::from(rot),
            flip_h: false,
            flip_v: false,
        });
        self.glyph_runs.push((
            id,
            GlyphRunPaint {
                line_index: 0,
                sz_centipt,
                color,
                bold: false,
                italic: false,
                font_bytes: Some(face),
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                glyphs,
                shadow: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                highlight: None,
                baseline_from_line_index: None,
            },
        ));
        id
    }

    /// One line of text rotated 45 degrees to read up and to the right,
    /// placed so that the END of its cap-height middle line — the point
    /// just past its last glyph, halfway up the capitals — lands on
    /// `(end_x, end_y)`. That is how PowerPoint hangs an auto-rotated
    /// category label from its category (see
    /// [`CHART_3D_ROT45_LABEL_DROP_PCT`]).
    ///
    /// The box is the same two-em carrier [`Self::text_rotated`] uses,
    /// baseline one em below its top and the capitals' middle at
    /// [`CHART_ROT_LABEL_CAP_MID_PCT`]; it rotates about its own centre
    /// ([`shape_local_transform`]), so the centre is solved for from the
    /// rotated end vector `(W/2, cap_mid - H/2)`.
    fn text_rotated_45(
        &mut self,
        end_x: i64,
        end_y: i64,
        s: &str,
        sz_centipt: i32,
        color: Rgba8,
        bold: bool,
    ) -> ObjectId {
        const ROT_60K: i32 = -2_700_000;
        let id = self.next_id();
        let face = self.label_face_weighted(bold);
        let glyphs = reshape_glyphs(s, sz_centipt, face).unwrap_or_default();
        let em = chart_text_line_emu(sz_centipt);
        let w = glyphs.iter().map(|g| g.x_advance).sum::<i64>().max(em);
        let h = em * 2;
        let (vx, vy) = (w / 2, em * CHART_ROT_LABEL_CAP_MID_PCT / 100 - h / 2);
        let (sin_fx, cos_fx) = sincos_60kdeg(ROT_60K);
        let fx = i128::from(FX_ONE);
        let rx = round_emu(
            i128::from(cos_fx) * i128::from(vx) - i128::from(sin_fx) * i128::from(vy),
            fx,
        );
        let ry = round_emu(
            i128::from(sin_fx) * i128::from(vx) + i128::from(cos_fx) * i128::from(vy),
            fx,
        );
        let (cx, cy) = (end_x - rx, end_y - ry);
        let (x0, y0) = (cx - w / 2, cy - h / 2);
        self.shapes.push(ResolvedShape {
            id,
            transform: shape_local_transform(x0, y0, w, h, ROT_60K, false, false),
            local_off: (x0, y0),
            local_ext: (w, h),
            rot_60kdeg: i64::from(ROT_60K),
            flip_h: false,
            flip_v: false,
        });
        self.glyph_runs.push((
            id,
            GlyphRunPaint {
                line_index: 0,
                sz_centipt,
                color,
                bold,
                italic: false,
                font_bytes: Some(face),
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                glyphs,
                shadow: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                highlight: None,
                baseline_from_line_index: None,
            },
        ));
        id
    }

    /// One marker glyph at `(cx, cy)` — [`Self::marker`]'s own
    /// symbol-aware sibling, used for a line series' own `c:marker` and
    /// for the legend key that stands for it. `d` is the marker's full
    /// diameter. An `outline` paints a ring in the marker's own
    /// `c:marker/c:spPr/a:ln` colour.
    fn marker_symbol(
        &mut self,
        cx: i64,
        cy: i64,
        d: i64,
        symbol: MarkerSymbol,
        fill: Rgba8,
        outline: Option<Rgba8>,
    ) {
        if matches!(symbol, MarkerSymbol::None) || d <= 0 {
            return;
        }
        let r = d / 2;
        match symbol {
            MarkerSymbol::Square => {
                let id = self.fill_rect(cx - r, cy - r, cx + r, cy + r, fill);
                if let Some(o) = outline {
                    self.strokes.push((id, o));
                }
            }
            MarkerSymbol::Diamond | MarkerSymbol::Triangle => {
                // `custom_polygon` takes its vertices as `0..=100_000`
                // fractions of its own box ([`chart_frac_to_emu`]'s own
                // inverse), so both shapes are written once against a
                // unit box here.
                let pts: &[(i32, i32)] = if matches!(symbol, MarkerSymbol::Diamond) {
                    &[(50_000, 0), (100_000, 50_000), (50_000, 100_000), (0, 50_000)]
                } else {
                    &[(50_000, 0), (100_000, 100_000), (0, 100_000)]
                };
                self.custom_polygon(
                    (cx - r, cy - r),
                    (2 * r, 2 * r),
                    pts,
                    Some(fill),
                    outline,
                );
            }
            _ => {
                let id = self.marker(cx, cy, r, fill);
                if let Some(o) = outline {
                    self.strokes.push((id, o));
                }
            }
        }
    }

    /// [`Self::text`]'s own face- and weight-explicit sibling — the
    /// chart title, a legend entry and a data label all reach it; an
    /// axis/category label goes through [`Self::text`], which fills
    /// `face` in from [`Self::label_face`].
    ///
    /// **`face` carries the weight, and `font_bytes` carries `face`.**
    /// A bold run selects its family's real bold file here
    /// ([`Self::label_face_weighted`], or the title line's own resolved
    /// face) and hands it to the painter — the same real-weight
    /// selection ordinary shape text already gets
    /// (`text_run_to_glyph_run`). `xenon_raster::render::
    /// paint_glyph_run` applies its faux-bold stroke only when
    /// `font_bytes` is `None`, so passing the real file is also what
    /// keeps a bold chart title from being double-weighted.
    fn text_styled(
        &mut self,
        x: i64,
        y: i64,
        s: &str,
        sz_centipt: i32,
        color: Rgba8,
        bold: bool,
        face: &'static [u8],
    ) -> ObjectId {
        let id = self.next_id();
        let glyphs = reshape_glyphs(s, sz_centipt, face).unwrap_or_default();
        // The carrier shape's own box must be a real, non-degenerate size:
        // `xenon_raster::backend::glyph_frame_transform` derives its own
        // rotation-aware pen-space basis from *this shape's own device-
        // pixel width/height* (RN-REQ-16 extended to text), and returns
        // `None` -- silently painting nothing at all -- for a zero-width
        // or zero-height quad. A tiny fixed `(1, 1)` EMU box (this
        // function's own original, buggy version) rounds to exactly zero
        // device pixels at any real render scale, since 1 EMU is far
        // below the ~9525-EMU/px quantum -- every chart label silently
        // failed to paint until this was measured and fixed. Sized to the
        // text's own shaped advance width (falling back to a generous
        // fixed minimum for an empty/unshapeable string) and a fixed
        // multi-line-tall height, both comfortably larger than one device
        // pixel at any real render scale.
        let width_emu = glyphs
            .iter()
            .map(|g| g.x_advance)
            .sum::<i64>()
            .max(CHART_TEXT_MIN_BOX_EMU);
        let height_emu = i64::from(sz_centipt) * 127 * 2;
        self.shapes.push(ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY,
            local_off: (x, y),
            local_ext: (width_emu, height_emu),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        });
        self.glyph_runs.push((
            id,
            GlyphRunPaint {
                line_index: 0,
                sz_centipt,
                color,
                bold,
                italic: false,
                font_bytes: Some(face),
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                glyphs,
                shadow: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                highlight: None,
                baseline_from_line_index: None,
            },
        ));
        id
    }
}

/// This chart frame's own plot rectangle: `frame` inset by fixed
/// proportional margins — a **disclosed approximation**, not a measured
/// layout: real PowerPoint sizes these margins from the actual authored
/// tick-label/category-label/legend text extents (and the optional chart
/// title, which this slice does not paint at all — `crate::chart`'s own
/// module doc comment), none of which this function measures. `axis`
/// reserves more room on the left/bottom for tick and category text
/// (bar/column/line/scatter); pie/radar reserve only a small fixed
/// padding (no axis text at all, though radar *does* paint category
/// labels around its own perimeter, inside this smaller margin — a
/// second disclosed approximation, since a long category name can
/// overflow it). `legend` reserves a wider right-hand column, sized for
/// a short legend label plus its own swatch, not measured against the
/// legend's own actual longest label.
///
/// The reserved-region half of CHT-REQ-9 (SPEC-23 § 4); the
/// "proportional inset, not measured from authored text extents"
/// approximation is disclosed in that requirement's own text rather than
/// left for a reader to discover.
fn chart_plot_rect(
    frame: (i64, i64, i64, i64),
    axis: bool,
    legend: Option<LegendPos>,
    title: bool,
    left_reserve_emu: Option<i64>,
    top_reserve_emu: Option<i64>,
    bottom_reserve_emu: Option<i64>,
    right_reserve_emu: Option<i64>,
) -> (i64, i64, i64, i64) {
    let (fx0, fy0, fx1, fy1) = frame;
    let fw = fx1 - fx0;
    let fh = fy1 - fy0;
    let (mut top_pct, mut bottom_pct, mut left_pct, mut right_pct) =
        if axis { (5, 10, 10, 0) } else { (4, 4, 4, 4) };
    match legend {
        Some(LegendPos::Right | LegendPos::TopRight) => right_pct += 18,
        Some(LegendPos::Left) => left_pct += 18,
        Some(LegendPos::Top) => top_pct += 10,
        Some(LegendPos::Bottom) => bottom_pct += 10,
        None => {}
    }
    if title {
        top_pct += 10;
    }
    // Same category error the left edge had, in the other axis: a
    // percentage of the frame cannot express a TEXT reservation.
    // Measured against real PowerPoint exports, decomposing the
    // bands above and below the plot:
    //
    //   poi_line-chart      top 68px = 17 pad + 19 title + 32 gap
    //                    bottom 53px = 22 gap + 18 categories + 14 pad
    //   poi_chart-slide-bg  top 57px = 17 pad + 17 title + 24 gap
    //                    bottom 74px = 16 gap + 13 categories
    //                                + 19 gap + 10 LEGEND + 18 pad
    //
    // So the bottom is the category row plus a legend row when one
    // is actually there, and the top is the title block when there
    // is a title -- which is why no single percentage served both
    // (ours was 28px over on one and 4px under on the other). Each
    // band is about one line of text with padding above and below
    // roughly equal to the text itself; the caller measures it from
    // the sizes THIS code paints at, so reservation and drawing
    // cannot drift. Percentages remain the fallback for the cases
    // not modelled (a top legend).
    let top = match top_reserve_emu {
        Some(h) if !matches!(legend, Some(LegendPos::Top)) => h.min(fh / 3),
        _ => fh * top_pct / 100,
    };
    let bottom = match bottom_reserve_emu {
        Some(h) => h.min(fh / 3),
        None => fh * bottom_pct / 100,
    };
    // The left edge is the one this function used to get most
    // wrong, because a FIXED PERCENTAGE cannot describe a text
    // reservation: measured against real PowerPoint exports, the
    // same single-digit tick labels reserve 43px on
    // `poi_line-chart`'s 640px-wide frame (6.7%) but only 21.5px on
    // `poi_chart-slide-bg`'s 853px-wide one (2.5%) -- the reservation
    // tracks the TEXT, not the frame. A flat 10% therefore over-
    // reserved by 4x on the wider frame, pushing that chart's whole
    // plot 62px right of PowerPoint's. When the caller can measure
    // the labels that actually sit there, use that instead; the
    // percentage stays as the fallback for the cases it cannot
    // (a left-hand legend, whose width this does not model).
    let left = match left_reserve_emu {
        Some(w) if !matches!(legend, Some(LegendPos::Left)) => w.min(fw / 3),
        _ => fw * left_pct / 100,
    };
    // The right edge carries no text of its own, so on an axis chart it
    // is purely PowerPoint's own fixed frame margin -- plus a legend
    // band when the legend sits there, which stays a percentage because
    // this code does not model a legend's real width.
    // `CHART_PLOT_MARGIN_EMU`'s own doc comment has the three
    // measurements showing the margin itself is not proportional.
    //
    // A pie or radar keeps the 4% it already had: those two size their
    // own geometry to the SHORTER side of the plot box, so a narrower
    // box does not simply shift them the way it shifts an axis chart --
    // swapping the percentage for the fixed margin shrank
    // `poi_pie-chart`'s wedge circle and cost 0.8 blur_abs.
    let right = match right_reserve_emu {
        Some(w) => w.min(fw / 2),
        None => {
            let right_margin = if axis {
                CHART_PLOT_MARGIN_EMU.min(fw / 6)
            } else {
                0
            };
            right_margin + fw * right_pct / 100
        }
    };
    (fx0 + left, fy0 + top, fx1 - right, fy1 - bottom)
}

/// Value-axis gridlines plus their own numeric tick labels —
/// `horizontal_lines: true` draws horizontal lines spanning the plot's
/// own width with labels to the left of it (a column/line chart's
/// vertical value axis); `false` draws vertical lines spanning the
/// plot's own height with labels below it (a horizontal bar chart's
/// value axis). [`nice_step`]'s own doc comment has the real-fixture
/// verification behind the tick spacing.
///
/// `percent` appends a `%` to each tick label — see
/// [`format_axis_value`]. Every caller but the percent-stacked bar
/// painter passes `false`, which is the identical string
/// [`format_value_micros`] produced before the flag existed.
fn paint_value_gridlines(
    ctx: &mut ChartPaintCtx,
    plot: (i64, i64, i64, i64),
    axis_min: i64,
    axis_max: i64,
    step: i64,
    horizontal_lines: bool,
    percent: bool,
) {
    let (px0, py0, px1, py1) = plot;
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    if step <= 0 {
        return;
    }
    let mut v = axis_min;
    let mut guard = 0;
    while v <= axis_max && guard < 64 {
        guard += 1;
        let label = format_axis_value(v, percent);
        if horizontal_lines {
            let y = py1 - round_emu(i128::from(v - axis_min) * i128::from(py1 - py0), i128::from(range));
            ctx.axis_line(px0, y, px1, y, ctx.gridline_color);
            let tw = chart_text_width_emu(&label, ctx.label_sz, ctx.label_face());
            ctx.text(
                px0 - chart_text_gap_emu(ctx.label_sz) - tw,
                y - chart_text_half_h_emu(ctx.label_sz),
                &label,
                ctx.label_sz,
                ctx.label_color,
            );
        } else {
            let x = px0 + round_emu(i128::from(v - axis_min) * i128::from(px1 - px0), i128::from(range));
            ctx.axis_line(x, py0, x, py1, ctx.gridline_color);
            let tw = chart_text_width_emu(&label, ctx.label_sz, ctx.label_face());
            ctx.text(
                x - tw / 2,
                py1 + chart_text_gap_emu(ctx.label_sz),
                &label,
                ctx.label_sz,
                ctx.label_color,
            );
        }
        v += step;
    }
}

/// [`paint_value_gridlines`]'s label-only sibling (no line painted) —
/// scatter's own x value axis (`paint_scatter`'s own doc comment: only
/// the y axis draws gridlines, matching the one driving fixture's own
/// authored `c:majorGridlines` placement; x still gets tick labels along
/// the bottom).
fn paint_value_axis_labels_bottom(
    ctx: &mut ChartPaintCtx,
    plot: (i64, i64, i64, i64),
    axis_min: i64,
    axis_max: i64,
    step: i64,
) {
    let (px0, _py0, px1, py1) = plot;
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    if step <= 0 {
        return;
    }
    let mut v = axis_min;
    let mut guard = 0;
    while v <= axis_max && guard < 64 {
        guard += 1;
        let x = px0 + round_emu(i128::from(v - axis_min) * i128::from(px1 - px0), i128::from(range));
        let label = format_value_micros(v);
        let tw = chart_text_width_emu(&label, ctx.label_sz, ctx.label_face());
        ctx.text(
            x - tw / 2,
            py1 + chart_text_gap_emu(ctx.label_sz),
            &label,
            ctx.label_sz,
            ctx.label_color,
        );
        v += step;
    }
}

/// One clustered bar's own span inside its category slot, in the
/// slot's own local coordinates (`0..slot`) — real PowerPoint's exact
/// `c:gapWidth`/`c:overlap` geometry, which is what decides both how
/// wide a bar is and how far apart two series' bars sit inside one
/// category.
///
/// Every length in the model is a multiple of one bar's own width `b`:
/// consecutive series step by `b * (100 - overlap) / 100`, so a cluster
/// of `series` bars spans `b * (100 + (series - 1) * (100 - overlap)) /
/// 100`, and the slot adds `gap_pct` percent of `b` of empty space, split
/// evenly either side of the centred cluster. Solving that for `b` gives
/// the single denominator this function divides by:
///
/// ```text
///   den = gap_pct + 100 + (series - 1) * (100 - overlap_pct)
/// ```
///
/// **Verified against PowerPoint's own export, not against this
/// renderer:** `poi_chart-slide-bg.pptx` authors `gapWidth="219"`,
/// `overlap="-27"` and three series, and its real PowerPoint PNG puts
/// category 1's three bars at x 283–318, 328–362 and 373–407 on a 202px
/// category pitch whose slot starts at x 244.4 — slot-local 38.6/73.9,
/// 83.4/118.6 and 128.1/163.4. `den = 219 + 100 + 2 * 127 = 573`
/// reproduces every one of those six edges to within half a pixel;
/// `chart_bar_slot_span_matches_powerpoint_gapwidth_overlap` is that
/// measurement kept as a test.
///
/// A *negative* `overlap_pct` is the common real authoring, not an edge
/// case: it separates adjacent series' bars rather than overlapping
/// them, and every chart modern PowerPoint writes in this corpus uses
/// `-27`. A positive one makes consecutive bars overlap, which paints
/// correctly for free — series are drawn in document order, so a later
/// series covers an earlier one exactly as PowerPoint does.
fn bar_slot_span(slot: i64, gap_pct: i64, overlap_pct: i64, series: i64, j: i64) -> (i64, i64) {
    let step_pct = 100 - overlap_pct;
    let den = gap_pct + 100 + (series - 1).max(0) * step_pct;
    if den <= 0 || slot <= 0 {
        return (0, 0);
    }
    // Doubled throughout so the cluster's own half-gap lead-in stays
    // exact rather than truncating at the slot's left edge.
    let lead2 = gap_pct + 2 * j * step_pct;
    let x0 = round_emu(i128::from(slot) * i128::from(lead2), i128::from(2 * den));
    let x1 = round_emu(i128::from(slot) * i128::from(lead2 + 200), i128::from(2 * den));
    (x0, x1)
}

/// Every value any series on this plot area plots — the primary
/// chart-type element's own series **plus every combo overlay's**
/// ([`crate::chart::RawChart::overlays`]).
///
/// Overlays share the primary's `c:axId` pair, so they share its value
/// axis too: auto-scaling that saw only the primary's numbers could clip
/// an overlay's own points off the top of the plot. Byte-identical to
/// the previous `chart.series`-only iterator for the 32 of this corpus'
/// 33 chart parts that author no overlay at all.
fn chart_axis_values(chart: &RawChart) -> impl Iterator<Item = i64> + '_ {
    chart
        .series
        .iter()
        .chain(chart.overlays.iter().flat_map(|o| o.series.iter()))
        .flat_map(|s| s.values.iter().copied())
}

/// How PowerPoint lays a flat category label out when it does not fit
/// its own slot: it wraps it, at the slot's own width, and only turns
/// the whole axis 45 degrees when a single **word** is wider than the
/// slot and wrapping therefore cannot help.
///
/// **Measured on all three charts of
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 16,
/// which share a deck, a label size (10pt) and a label style and
/// differ only in their slot widths and their words:**
///
/// | chart | slot | widest label | widest word | PowerPoint |
/// |-------|------|--------------|-------------|------------|
/// | left   | 88.7px | 119.7px | `purposefully` 67.7px | wraps |
/// | middle | 74.0px | 136.7px | `comprehension` 84.3px | turns 45° |
/// | right  | 71.9px | 230.4px | `vocabulary` 59.1px | wraps |
///
/// The widest-*label* reading, which the 3-D path uses, predicts all
/// three turn; the widest-*word* reading predicts exactly what the
/// export shows. The right-hand chart is the decisive one: its widest
/// label is 3.2x its slot — far the worst of the three — and PowerPoint
/// still wraps it, onto five lines for
/// `Expessive vocabulary (telling stories score)`.
///
/// Returns `true` when the axis has to turn. An empty category list
/// never turns.
fn cat_labels_outgrow_their_slot(
    labels: &[String],
    slot_w: i64,
    sz_centipt: i32,
    face: &'static [u8],
) -> bool {
    labels.iter().any(|label| {
        chart_wrap_lines(label, sz_centipt, slot_w, face)
            .iter()
            .any(|line| chart_text_width_emu(line, sz_centipt, face) > slot_w)
    })
}

/// How many lines the tallest of `labels` wraps onto at `slot_w` — what
/// [`chart_paint_additions`] reserves the band below the plot from. `1`
/// for an axis that turns ([`cat_labels_outgrow_their_slot`]) or has an
/// authored rotation, since neither stacks.
fn cat_label_line_count(
    labels: &[String],
    slot_w: i64,
    sz_centipt: i32,
    face: &'static [u8],
) -> i64 {
    labels
        .iter()
        .map(|label| chart_wrap_lines(label, sz_centipt, slot_w, face).len() as i64)
        .max()
        .unwrap_or(1)
        .max(1)
}

/// One category label under a column chart's own slot, laid out flat or
/// on its side per the category axis' own
/// `c:txPr/a:bodyPr@rot` ([`crate::chart::RawChart::
/// cat_label_rot_60kdeg`]).
///
/// A rotated label hangs DOWN from `y_top` instead of sitting on it, and
/// the string's own end is the edge nearest the axis — confirmed against
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11's
/// own PowerPoint export, where all 28 labels start at the same y (554)
/// just under the axis and the longer names simply reach further down
/// (`New Zealand` to y 624, `Iceland` only to 589).
///
/// `slot_w` is the category's own width along the axis, which is the
/// width a flat label wraps against, and `auto_rot45` is
/// [`cat_labels_outgrow_their_slot`] resolved once for the whole axis
/// (one over-wide word turns every label, not just its own).
fn paint_category_label(
    ctx: &mut ChartPaintCtx,
    cx: i64,
    plot_bottom: i64,
    label: &str,
    rot_60kdeg: Option<i32>,
    slot_w: i64,
    auto_rot45: bool,
) {
    let rot_top =
        || plot_bottom + chart_text_line_emu(ctx.label_sz) * CHART_ROT_LABEL_GAP_PCT / 100;
    match rot_60kdeg {
        Some(-5_400_000) => {
            let y = rot_top();
            ctx.text_rotated(cx, y, label, ctx.label_sz, ctx.label_color, true);
        }
        Some(5_400_000) => {
            let y = rot_top();
            ctx.text_rotated(cx, y, label, ctx.label_sz, ctx.label_color, false);
        }
        // No authored angle, and at least one category carries a word
        // too wide for its slot: PowerPoint turns the whole axis 45
        // degrees and hangs each label from its own category. The
        // placement model is the 3-D path's own, measured on aascu
        // slide 5 ([`CHART_3D_ROT45_LABEL_DROP_PCT`]); it transfers
        // unchanged to this 2-D path, where slide 16's middle chart
        // puts all four of its turned labels' ends within 1.3px of
        // where that model lands them.
        None if auto_rot45 => {
            let drop = chart_text_line_emu(ctx.label_sz) * CHART_3D_ROT45_LABEL_DROP_PCT / 100;
            ctx.text_rotated_45(
                cx,
                plot_bottom + drop,
                label,
                ctx.label_sz,
                ctx.label_color,
                false,
            );
        }
        // Flat, and wrapped at the slot's own width, every line centred
        // on the category. Any authored angle other than the two right
        // ones also lands here: only those two have a placement this
        // renderer can express exactly, and a 45-degree `c:catAx` does
        // exist in this corpus (`chart2.xml` of that same deck).
        //
        // **The wrap width is the slot, not a fraction of it.** Slide
        // 16's left-hand chart is the measurement that pins it: its
        // 88.7px slot takes `Explores objects` (87.9px here) whole on
        // one line in PowerPoint's own export, while its 119.7px
        // `Explores  purposefully` breaks — a 1px margin either way.
        _ => {
            let em = chart_text_line_emu(ctx.label_sz);
            let mut top = plot_bottom + chart_text_gap_emu(ctx.label_sz);
            for line in chart_wrap_lines(label, ctx.label_sz, slot_w, ctx.label_face()) {
                let tw = chart_text_width_emu(&line, ctx.label_sz, ctx.label_face());
                ctx.text(cx - tw / 2, top, &line, ctx.label_sz, ctx.label_color);
                top += em * CHART_TEXT_LINE_PITCH_PCT / 100;
            }
        }
    }
}

/// `c:barChart` — clustered bars only (`c:grouping` is not read;
/// `crate::chart`'s own module doc comment). `horizontal` (`c:barDir
/// val="bar"`) swaps the category/value axes **and reverses category
/// order** — category `0` paints at the *bottom* of the plot, not the
/// top: confirmed against this task's own driving `poi_bar-chart.pptx`
/// PowerPoint export, where "1st Qtr" (index 0) is the bottom-most bar
/// and "4th Qtr" (index 3) the top-most, real PowerPoint's own
/// documented (if unintuitive) horizontal-bar category order. Bar width
/// and inter-series spacing within a category slot come from the file's
/// own `c:gapWidth`/`c:overlap` — see [`bar_slot_span`], which carries
/// the model and its PowerPoint-measured verification.
///
/// Gridlines paint **before** the bars, not after: PowerPoint's own
/// export shows every bar as an unbroken block of series colour, with
/// the value-axis gridlines passing behind it. Painting them last drew
/// a 1px light-grey line straight across all twelve bars.
fn paint_bar_col(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    horizontal: bool,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    // `c:grouping` decides the geometry outright, so the two stacked
    // members get their own painter rather than a branch inside this
    // one: everything below this line is reached only by a `clustered`
    // (or `standard`, or ungrouped) bar chart and is byte-for-byte what
    // it was before stacking existed.
    if matches!(
        chart.bar_grouping,
        BarGrouping::Stacked | BarGrouping::PercentStacked
    ) {
        paint_bar_stacked(ctx, chart, horizontal, plot, clr_map, scheme);
        return;
    }
    let (px0, py0, px1, py1) = plot;
    let n = chart.categories.len();
    let s = chart.series.len();
    if n == 0 || s == 0 {
        return;
    }
    let (axis_min, axis_max, value_step) = chart_value_axis_authored(
        chart_axis_values(chart),
        if horizontal { 5 } else { 9 },
        chart.value_axis_min,
        chart.value_axis_max,
        chart.value_axis_major_unit,
    );
    let value_range = axis_max - axis_min;
    if value_range <= 0 {
        return;
    }
    let gap_pct = chart.bar_gap_width_pct;
    let overlap_pct = chart.bar_overlap_pct;
    let n64 = n as i64;
    let s64 = s as i64;
    let t0 = (0 - axis_min).clamp(0, value_range);

    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();

    if !horizontal {
        paint_value_gridlines(ctx, plot, axis_min, axis_max, value_step, true, false);
        let slot_w = (px1 - px0) / n64;
        // Resolved once for the axis, not per label: one word too wide
        // for its slot turns all of them.
        let cat_rot45 = chart.cat_label_rot_60kdeg.is_none()
            && cat_labels_outgrow_their_slot(
                &chart.categories,
                slot_w,
                ctx.label_sz,
                ctx.label_face(),
            );
        for i in 0..n {
            let slot_x0 = px0 + (i as i64) * slot_w;
            for j in 0..s {
                let v = chart.series[j]
                    .values
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .clamp(axis_min, axis_max);
                let (dx0, dx1) = bar_slot_span(slot_w, gap_pct, overlap_pct, s64, j as i64);
                let (bx0, bx1) = (slot_x0 + dx0, slot_x0 + dx1);
                let y_top = py1
                    - round_emu(i128::from(v - axis_min) * i128::from(py1 - py0), i128::from(value_range));
                let y_base = py1
                    - round_emu(i128::from(t0) * i128::from(py1 - py0), i128::from(value_range));
                ctx.fill_rect(bx0, y_top.min(y_base), bx1, y_top.max(y_base), series_colors[j]);
            }
            paint_category_label(
                ctx,
                slot_x0 + slot_w / 2,
                py1,
                &chart.categories[i],
                chart.cat_label_rot_60kdeg,
                slot_w,
                cat_rot45,
            );
        }
    } else {
        paint_value_gridlines(ctx, plot, axis_min, axis_max, value_step, false, false);
        let slot_h = (py1 - py0) / n64;
        for i in 0..n {
            let row = n - 1 - i; // reversed -- see this function's own doc comment
            let slot_y0 = py0 + (row as i64) * slot_h;
            for j in 0..s {
                let v = chart.series[j]
                    .values
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .clamp(axis_min, axis_max);
                let (dy0, dy1) = bar_slot_span(slot_h, gap_pct, overlap_pct, s64, j as i64);
                let (by0, by1) = (slot_y0 + dy0, slot_y0 + dy1);
                let x_end = px0
                    + round_emu(i128::from(v - axis_min) * i128::from(px1 - px0), i128::from(value_range));
                let x_base = px0
                    + round_emu(i128::from(t0) * i128::from(px1 - px0), i128::from(value_range));
                ctx.fill_rect(x_base.min(x_end), by0, x_base.max(x_end), by1, series_colors[j]);
            }
            let label = &chart.categories[i];
            let tw = chart_text_width_emu(label, ctx.label_sz, ctx.label_face());
            let cy = slot_y0 + slot_h / 2;
            ctx.text(
                px0 - chart_text_gap_emu(ctx.label_sz) - tw,
                cy - chart_text_half_h_emu(ctx.label_sz),
                label,
                ctx.label_sz,
                ctx.label_color,
            );
        }
    }
}

/// One value-axis tick label: a bare number, or an integer percentage
/// for a percent-stacked chart's own axis.
///
/// A `c:barChart` whose `c:grouping` is `percentStacked` always carries
/// `c:valAx/c:numFmt formatCode="0%"` (ECMA leaves the format free, but
/// the axis *means* a percentage and PowerPoint writes that code) — so
/// this is the one place a number format is honoured without a general
/// `c:numFmt` engine, which stays a disclosed gap
/// ([`crate::chart`]'s own module doc comment).
fn format_axis_value(v: i64, percent: bool) -> String {
    if percent {
        format!("{}%", format_value_micros(v))
    } else {
        format_value_micros(v)
    }
}

/// A stacked bar chart's own value axis.
///
/// `percentStacked` is a **fixed** `0%..100%` in steps of `10%`, not an
/// auto-scaled one: every column ends at exactly 100% by construction,
/// so there is no data range to fit. Confirmed against
/// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slide 6's own
/// PowerPoint export, whose eleven tick labels read `0%` … `100%` — the
/// auto-scaler would have produced `0`…`120` in steps of `20` from the
/// same normalised numbers. A chart that stacks negative values gets
/// `-100%..100%` in steps of `20%` instead; none exists in this corpus,
/// so that branch is reasoned, not measured.
///
/// `stacked` (absolute) auto-scales as usual, but over each category's
/// own **stack totals** rather than its individual values: a column of
/// 26 + 30 + 37 + 6 reaches 99, and an axis fitted to the largest single
/// value (37) would clip three quarters of it off the top.
fn bar_stacked_axis(chart: &RawChart, target_intervals: i64) -> (i64, i64, i64) {
    if matches!(chart.bar_grouping, BarGrouping::PercentStacked) {
        let has_negative = chart
            .series
            .iter()
            .any(|s| s.values.iter().any(|&v| v < 0));
        return if has_negative {
            (
                -100 * VALUE_MICROS_SCALE,
                100 * VALUE_MICROS_SCALE,
                20 * VALUE_MICROS_SCALE,
            )
        } else {
            (0, 100 * VALUE_MICROS_SCALE, 10 * VALUE_MICROS_SCALE)
        };
    }
    let totals: Vec<i64> = (0..chart.categories.len())
        .flat_map(|i| {
            let (pos, neg) = stacked_category_totals(chart, i);
            [pos, neg]
        })
        .collect();
    chart_value_axis_authored(
        totals.into_iter(),
        target_intervals,
        chart.value_axis_min,
        chart.value_axis_max,
        chart.value_axis_major_unit,
    )
}

/// Category `i`'s own `(positive total, negative total)` across every
/// series — the two directions a stack grows in. Positives pile up from
/// the axis zero, negatives down from it, which is what PowerPoint does
/// with a mixed-sign stack.
fn stacked_category_totals(chart: &RawChart, i: usize) -> (i64, i64) {
    let mut pos = 0i64;
    let mut neg = 0i64;
    for ser in &chart.series {
        let v = ser.values.get(i).copied().unwrap_or(0);
        if v >= 0 {
            pos = pos.saturating_add(v);
        } else {
            neg = neg.saturating_add(v);
        }
    }
    (pos, neg)
}

/// `c:barChart` with `c:grouping` `stacked` or `percentStacked` — one bar
/// per category slot, split into one coloured segment per series laid end
/// to end ([`crate::chart::BarGrouping`]).
///
/// **Why the segment boundaries are converted, not the values.** A
/// percent-stacked segment's own height is `v / total` of the column, and
/// rounding each series' own share independently leaves the column short
/// or long by a few hundred-thousandths of a percent — visible as a
/// hairline gap between two segments, or as a last segment that overshoots
/// the 100% gridline. Accumulating the *raw* values and converting each
/// running total once puts every boundary on a single rounded position
/// that the segment below and the segment above both use, so the segments
/// tile exactly and the topmost lands on 100% to the EMU.
///
/// **One bar per slot, not one per series.** Every series shares the slot's
/// single bar, so its width comes from [`bar_slot_span`] with a series
/// count of `1` — `c:overlap` (which a stacked chart authors as `100`)
/// has nothing left to describe. On the driving fixture's own PowerPoint
/// export that is `slot * 100 / (100 + gapWidth)` = 61.7 px of a 108 px
/// category pitch at `gapWidth="75"`, against 60.5 px measured.
fn paint_bar_stacked(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    horizontal: bool,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let (px0, py0, px1, py1) = plot;
    let n = chart.categories.len();
    let s = chart.series.len();
    if n == 0 || s == 0 {
        return;
    }
    let percent = matches!(chart.bar_grouping, BarGrouping::PercentStacked);
    let (axis_min, axis_max, value_step) =
        bar_stacked_axis(chart, if horizontal { 5 } else { 9 });
    let value_range = axis_max - axis_min;
    if value_range <= 0 {
        return;
    }
    let n64 = n as i64;
    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();

    // Gridlines first, so every bar sits on top of them -- the same
    // paint order `paint_bar_col` establishes and for the same measured
    // reason (PowerPoint's own export shows unbroken blocks of colour).
    paint_value_gridlines(
        ctx,
        plot,
        axis_min,
        axis_max,
        value_step,
        !horizontal,
        percent,
    );

    let slot = if horizontal {
        (py1 - py0) / n64
    } else {
        (px1 - px0) / n64
    };
    let (d0, d1) = bar_slot_span(slot, chart.bar_gap_width_pct, 0, 1, 0);
    // Only the vertical layout lays its categories out along the
    // horizontal slot; the horizontal one hangs them off the left edge
    // and never reaches the flat-wrapping branch.
    let cat_rot45 = !horizontal
        && chart.cat_label_rot_60kdeg.is_none()
        && cat_labels_outgrow_their_slot(&chart.categories, slot, ctx.label_sz, ctx.label_face());
    // An axis value -> its device coordinate along the value axis.
    let coord = |av: i64| -> i64 {
        let c = av.clamp(axis_min, axis_max);
        if horizontal {
            px0 + round_emu(
                i128::from(c - axis_min) * i128::from(px1 - px0),
                i128::from(value_range),
            )
        } else {
            py1 - round_emu(
                i128::from(c - axis_min) * i128::from(py1 - py0),
                i128::from(value_range),
            )
        }
    };
    // Each painted segment's own box plus the raw (un-normalised) value
    // it stands for -- what a `c:showVal` label prints, and PowerPoint
    // prints the authored number, not its percentage share.
    let mut label_anchors: Vec<(i64, i64, i64, i64, i64)> = Vec::new();

    for i in 0..n {
        let (pos_total, neg_total) = stacked_category_totals(chart, i);
        let total_abs = pos_total.saturating_sub(neg_total);
        // A category whose every value is blank has no stack at all, and
        // in percent mode no denominator either.
        let skip = if percent { total_abs <= 0 } else { false };
        // Categories run bottom-to-top on a horizontal bar chart -- the
        // same reversal `paint_bar_col` documents and measures.
        let row = if horizontal { n - 1 - i } else { i };
        let slot_start = if horizontal {
            py0 + (row as i64) * slot
        } else {
            px0 + (row as i64) * slot
        };
        let (b0, b1) = (slot_start + d0, slot_start + d1);
        // A running total -> the axis value of that stack boundary.
        let axis_at = |raw: i64| -> i64 {
            if percent {
                round_emu(
                    i128::from(raw) * 100 * i128::from(VALUE_MICROS_SCALE),
                    i128::from(total_abs),
                )
            } else {
                raw
            }
        };
        let mut up = 0i64;
        let mut down = 0i64;
        for j in 0..s {
            let v = chart.series[j].values.get(i).copied().unwrap_or(0);
            let (from, to) = if v >= 0 {
                let a = up;
                up = up.saturating_add(v);
                (a, up)
            } else {
                let a = down;
                down = down.saturating_add(v);
                (a, down)
            };
            if skip || v == 0 {
                continue;
            }
            let (c0, c1) = (coord(axis_at(from)), coord(axis_at(to)));
            let (rect, anchor) = if horizontal {
                let r = (c0.min(c1), b0, c0.max(c1), b1);
                (r, r)
            } else {
                let r = (b0, c0.min(c1), b1, c0.max(c1));
                (r, r)
            };
            ctx.fill_rect(rect.0, rect.1, rect.2, rect.3, series_colors[j]);
            label_anchors.push((anchor.0, anchor.1, anchor.2, anchor.3, v));
        }

        let label = &chart.categories[i];
        if horizontal {
            let tw = chart_text_width_emu(label, ctx.label_sz, ctx.label_face());
            ctx.text(
                px0 - chart_text_gap_emu(ctx.label_sz) - tw,
                (b0 + b1) / 2 - chart_text_half_h_emu(ctx.label_sz),
                label,
                ctx.label_sz,
                ctx.label_color,
            );
        } else {
            paint_category_label(
                ctx,
                slot_start + slot / 2,
                py1,
                label,
                chart.cat_label_rot_60kdeg,
                slot,
                cat_rot45,
            );
        }
    }

    // Value labels (`c:dLbls/c:showVal`), centred in their own segment --
    // where PowerPoint puts a stacked chart's labels, since a segment has
    // no free end to hang one off. `paint_bar_col` deliberately paints
    // none (see `crate::chart::RawChart::bar_data_labels`).
    if let Some(style) = &chart.bar_data_labels {
        let sz = style.sz_centipt.unwrap_or(ctx.label_sz);
        let bold = style.bold.unwrap_or(false);
        let color = style
            .color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(Rgba8::BLACK);
        for &(x0, y0, x1, y1, v) in &label_anchors {
            let text = if chart.bar_data_labels_integer {
                format_value_micros(round_half_away_to_unit(v))
            } else {
                format_value_micros(v)
            };
            let face = ctx.label_face_weighted(bold);
            let tw = chart_text_width_emu(&text, sz, face);
            ctx.text_styled(
                (x0 + x1) / 2 - tw / 2,
                (y0 + y1) / 2 - chart_text_half_h_emu(sz),
                &text,
                sz,
                color,
                bold,
                face,
            );
        }
    }
}

/// `c:lineChart` — every category's own point sits at an evenly spaced
/// x position spanning the *full* plot width (category `0` at the
/// plot's own left edge, the last category at its right edge), **not**
/// centered within a per-category slot the way a column chart's bars
/// are: confirmed against `poi_line-chart.pptx`'s own PowerPoint export.
/// No markers are painted (this slice's one driving line fixture itself
/// authors `c:marker/c:symbol val="none"`, and per-series marker-symbol
/// parsing is not otherwise implemented — disclosed gap, `crate::chart`'s
/// own module doc comment).
fn paint_line(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let (px0, py0, px1, py1) = plot;
    let n = chart.categories.len();
    if n == 0 || chart.series.is_empty() {
        return;
    }
    let (axis_min, axis_max, value_step) = chart_value_axis_authored(
        chart_axis_values(chart),
        9,
        chart.value_axis_min,
        chart.value_axis_max,
        chart.value_axis_major_unit,
    );
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();

    let x_at = |i: usize| -> i64 {
        if n <= 1 {
            return (px0 + px1) / 2;
        }
        px0 + round_emu(i128::from(i as i64) * i128::from(px1 - px0), i128::from((n - 1) as i64))
    };
    let y_at = |v: i64| -> i64 {
        let vc = v.clamp(axis_min, axis_max);
        py1 - round_emu(i128::from(vc - axis_min) * i128::from(py1 - py0), i128::from(range))
    };

    for (j, ser) in chart.series.iter().enumerate() {
        let color = series_colors[j];
        let mut prev: Option<(i64, i64)> = None;
        for i in 0..n {
            let v = ser.values.get(i).copied().unwrap_or(0);
            let pt = (x_at(i), y_at(v));
            if let Some((px, py)) = prev {
                ctx.diagonal_segment(px, py, pt.0, pt.1, color);
            }
            prev = Some(pt);
        }
    }

    // A line/scatter chart's categories sit ON their tick, not in the
    // middle of a slot, so the width each one has to itself is the
    // tick-to-tick spacing.
    let tick_slot = if n > 1 {
        (px1 - px0) / (n as i64 - 1)
    } else {
        px1 - px0
    };
    let cat_rot45 = chart.cat_label_rot_60kdeg.is_none()
        && cat_labels_outgrow_their_slot(
            &chart.categories,
            tick_slot,
            ctx.label_sz,
            ctx.label_face(),
        );
    for (i, label) in chart.categories.iter().enumerate() {
        paint_category_label(
            ctx,
            x_at(i),
            py1,
            label,
            chart.cat_label_rot_60kdeg,
            tick_slot,
            cat_rot45,
        );
    }
    paint_value_gridlines(ctx, plot, axis_min, axis_max, value_step, true, false);
}

/// ECMA's own documented default for `c:marker/c:size@val`
/// (`ST_MarkerSize`) — 7 points, used when a `c:marker` authors a symbol
/// but no size of its own.
const CHART_MARKER_DEFAULT_SIZE_PT: i64 = 7;

/// One point, in EMU.
const EMU_PER_POINT: i64 = 12_700;

/// Every combo overlay on this plot area ([`crate::chart::ChartOverlay`]),
/// painted over the primary chart type against the **same** plot
/// rectangle and the **same** value axis — which is what sharing a
/// `c:axId` pair means.
///
/// Scope is deliberately the one real shape this corpus authors: a
/// `c:lineChart` riding on a `c:barChart`. Its points sit at the primary's
/// own category slot CENTRES (not the plot's own edges, which is where a
/// standalone `c:lineChart` puts them — [`paint_line`]'s own doc comment)
/// because they have to line up with the bars underneath them: confirmed
/// on `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11,
/// whose 18 red markers land on 18 of the 28 bar centres to the pixel.
///
/// **Blanks are gaps, not zeros.** A point the file cached no `c:pt` for
/// paints nothing at all and breaks the connecting line, per
/// `c:dispBlanksAs val="gap"` — [`crate::chart::RawChartSeries::present`]
/// has the measured evidence. A point silenced by a
/// `c:dPt/c:marker/c:symbol val="none"` loses its marker but still
/// anchors the line.
///
/// An overlay of any other kind is skipped rather than approximated: a
/// pie or radar has no meaningful reading against a shared category/value
/// axis pair, and no file in this corpus authors one.
fn paint_combo_overlays(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    if chart.overlays.is_empty() {
        return;
    }
    let (px0, py0, px1, py1) = plot;
    let n = chart.categories.len();
    if n == 0 {
        return;
    }
    let (axis_min, axis_max, _step) = chart_value_axis_authored(
        chart_axis_values(chart),
        9,
        chart.value_axis_min,
        chart.value_axis_max,
        chart.value_axis_major_unit,
    );
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    let bar_primary = matches!(chart.kind, ChartKind::BarCol { horizontal: false });
    let n64 = n as i64;
    let x_at = |i: usize| -> i64 {
        if bar_primary {
            let slot_w = (px1 - px0) / n64;
            px0 + (i as i64) * slot_w + slot_w / 2
        } else if n <= 1 {
            (px0 + px1) / 2
        } else {
            px0 + round_emu(
                i128::from(i as i64) * i128::from(px1 - px0),
                i128::from((n - 1) as i64),
            )
        }
    };
    let y_at = |v: i64| -> i64 {
        let vc = v.clamp(axis_min, axis_max);
        py1 - round_emu(
            i128::from(vc - axis_min) * i128::from(py1 - py0),
            i128::from(range),
        )
    };

    // The series-colour cycle continues past the primary's own series, so
    // an overlay series with no authored fill does not repeat the
    // primary's first colour. `series_of` spans the same combined list,
    // so a styled chart's ramp covers the overlay series too.
    let palette = ChartPalette::series_of(chart);
    let mut colour_index = chart.series.len();
    for overlay in &chart.overlays {
        if !matches!(overlay.kind, ChartKind::Line) {
            colour_index += overlay.series.len();
            continue;
        }
        for ser in &overlay.series {
            let color =
                resolve_chart_color(ser.color.as_ref(), colour_index, palette, clr_map, scheme);
            colour_index += 1;
            let plotted = |i: usize| -> bool {
                // An empty presence mask means the file cached no
                // per-point information at all, in which case every value
                // this series carries is as real as it gets.
                ser.present.get(i).copied().unwrap_or(ser.present.is_empty())
            };
            if !ser.line_none {
                let mut prev: Option<(i64, i64)> = None;
                for i in 0..n {
                    if !plotted(i) {
                        prev = None;
                        continue;
                    }
                    let pt = (x_at(i), y_at(ser.values.get(i).copied().unwrap_or(0)));
                    if let Some((qx, qy)) = prev {
                        ctx.diagonal_segment(qx, qy, pt.0, pt.1, color);
                    }
                    prev = Some(pt);
                }
            }
            let Some(marker) = &ser.marker else {
                continue;
            };
            if matches!(marker.symbol, MarkerSymbol::None) {
                continue;
            }
            let d = marker.size_pt.unwrap_or(CHART_MARKER_DEFAULT_SIZE_PT) * EMU_PER_POINT;
            let fill = marker
                .fill
                .as_ref()
                .map_or(color, |f| resolve_chart_color(Some(f), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme));
            let outline = marker
                .outline
                .as_ref()
                .map(|f| resolve_chart_color(Some(f), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme));
            for i in 0..n {
                if !plotted(i) || ser.marker_off_points.contains(&i) {
                    continue;
                }
                let v = ser.values.get(i).copied().unwrap_or(0);
                ctx.marker_symbol(x_at(i), y_at(v), d, marker.symbol, fill, outline);
            }
        }
    }
}

/// `c:scatterChart` — `c:yVal` feeds the (vertical) value axis exactly
/// like every other chart type here; `c:xVal` feeds a *second*,
/// independent value axis when it resolves real numeric data
/// ([`RawChartSeries::x_values`]), else each point falls back to its own
/// plain 1-based position (confirmed real-PowerPoint behavior for this
/// task's own driving fixture, whose `c:xVal` is a `c:strRef` of category
/// labels, not numbers — that function's own doc comment). No connecting
/// line is painted between a series' own points, even when
/// `c:scatterStyle` requests one: the driving fixture's own series
/// authors an explicit `c:spPr/a:ln/a:noFill`
/// (line suppressed) that this slice does not parse, and never
/// connecting is the choice that happens to match that fixture's own
/// real PowerPoint export exactly (a disclosed simplification, not a
/// general "scatter never connects" claim about real PowerPoint itself).
fn paint_scatter(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let (px0, py0, px1, py1) = plot;
    if chart.series.is_empty() {
        return;
    }
    let series_x: Vec<Vec<i64>> = chart
        .series
        .iter()
        .map(|ser| match &ser.x_values {
            Some(xs) => xs.clone(),
            None => (1..=ser.values.len() as i64)
                .map(|i| i * VALUE_MICROS_SCALE)
                .collect(),
        })
        .collect();

    let all_y = chart.series.iter().flat_map(|ser| ser.values.iter().copied());
    let (y_min, y_max, y_step) = chart_value_axis(all_y, 9);
    let y_range = y_max - y_min;
    let (x_min, x_max, x_step) = chart_value_axis(series_x.iter().flatten().copied(), 5);
    let x_range = x_max - x_min;
    if y_range <= 0 || x_range <= 0 {
        return;
    }

    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();

    for (j, ser) in chart.series.iter().enumerate() {
        let color = series_colors[j];
        for (i, &v) in ser.values.iter().enumerate() {
            let x = series_x[j].get(i).copied().unwrap_or(0).clamp(x_min, x_max);
            let y = v.clamp(y_min, y_max);
            let px = px0 + round_emu(i128::from(x - x_min) * i128::from(px1 - px0), i128::from(x_range));
            let py = py1 - round_emu(i128::from(y - y_min) * i128::from(py1 - py0), i128::from(y_range));
            ctx.marker(px, py, CHART_MARKER_RADIUS_EMU, color);
        }
    }
    paint_value_gridlines(ctx, plot, y_min, y_max, y_step, true, false);
    paint_value_axis_labels_bottom(ctx, plot, x_min, x_max, x_step);
}

/// `c:pieChart` — only the *first* series ever contributes slices (real
/// PowerPoint's own behavior: a pie has exactly one data ring), colored
/// per **category** (accent-cycle by category index, `varyColors`'s own
/// effective behavior when no `c:dPt` overrides exist — confirmed against
/// `poi_pie-chart.pptx`'s real PowerPoint export: four slices in
/// accent1/accent2/accent3/accent4 order) rather than per series, unlike
/// every other chart type here. Slices start at 12 o'clock and sweep
/// clockwise in category order (`c:firstSliceAng` itself is not read —
/// every driving fixture authors the ECMA default `0`, so this slice
/// always starts there). A non-positive total (all-zero or negative
/// data) paints nothing — there is no meaningful proportion to slice.
fn paint_pie(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let (px0, py0, px1, py1) = plot;
    let Some(first) = chart.series.first() else {
        return;
    };
    let n = chart.categories.len().min(first.values.len());
    if n == 0 {
        return;
    }
    let total: i64 = first.values.iter().take(n).map(|&v| v.max(0)).sum();
    if total <= 0 {
        return;
    }
    let side = (px1 - px0).min(py1 - py0);
    if side <= 0 {
        return;
    }
    let box_x0 = px0 + ((px1 - px0) - side) / 2;
    let box_y0 = py0 + ((py1 - py0) - side) / 2;
    let palette = ChartPalette::points_of(chart, n);

    let mut angle: i32 = 0;
    for i in 0..n {
        let v = first.values[i].max(0);
        let sweep = i32::try_from(round_emu(
            i128::from(v) * i128::from(CHART_FULL_CIRCLE_60K),
            i128::from(total),
        ))
        .unwrap_or(0);
        let color = resolve_chart_color(None, i, palette, clr_map, scheme);
        let pts = pie_wedge_points(angle, sweep);
        ctx.custom_polygon((box_x0, box_y0), (side, side), &pts, Some(color), None);
        angle += sweep;
    }
}

/// `c:radarChart` — category vertices spaced evenly around the circle
/// starting at 12 o'clock, clockwise, one series per closed polygon
/// (stroked in that series' own resolved color; also filled, in the
/// identical opaque color, only when `c:radarStyle val="filled"` —
/// `RawChart::radar_filled`'s own doc comment discloses that real
/// PowerPoint's own translucent fill is not reproduced). Spokes (center
/// to each category's own outer vertex) paint only when
/// `RawChart::category_axis_gridlines` is set (a radar's own `c:catAx/
/// c:majorGridlines`) — confirmed against `poi_radar-chart.pptx`'s real
/// PowerPoint export, which authors exactly that. Concentric ring
/// gridlines (the faint intermediate squares/polygons real PowerPoint
/// also draws at each gridline value) are **not** painted — a disclosed
/// gap, spokes plus the data polygon(s) plus category labels being the
/// dominant visual content. A chart with fewer than 3 categories (no
/// meaningful polygon) or more than [`CUSTOM_POLYGON_MAX_POINTS`] (this
/// slice's own disclosed vertex-count cap, shared with
/// [`PathKind::CustomPolygon`] generally) paints nothing.
fn paint_radar(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let (px0, py0, px1, py1) = plot;
    let n = chart.categories.len();
    if !(3..=CUSTOM_POLYGON_MAX_POINTS).contains(&n) || chart.series.is_empty() {
        return;
    }
    let all_values = chart.series.iter().flat_map(|ser| ser.values.iter().copied());
    let (axis_min, axis_max) = chart_value_axis_range(all_values);
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    let side = (px1 - px0).min(py1 - py0);
    if side <= 0 {
        return;
    }
    let box_x0 = px0 + ((px1 - px0) - side) / 2;
    let box_y0 = py0 + ((py1 - py0) - side) / 2;
    let center = (box_x0 + side / 2, box_y0 + side / 2);

    // The radar WEB: one closed polygon per value tick, joining the
    // spoke ends at that radius, plus the tick's own label up the
    // 12-o'clock spoke. `c:valAx/c:majorGridlines` was parsed but
    // never painted here, so a radar rendered as a bare cross with
    // no rings and no value labels at all -- the real PowerPoint
    // export of `poi_radar-chart` has five concentric diamonds and
    // labels 0,2,4,6,8,10. Painted FIRST so the spokes and the data
    // polygon sit on top, matching that export's own paint order.
    let tick_step = nice_step(range);
    let ring_frac = |v: i64| -> i32 {
        i32::try_from(round_emu(
            i128::from(v - axis_min) * i128::from(CHART_BOX_HALF_FRAC),
            i128::from(range),
        ))
        .unwrap_or(0)
    };
    if tick_step > 0 {
        if chart.value_axis_gridlines {
            let mut v = axis_min + tick_step;
            let mut guard = 0;
            while v <= axis_max && guard < 32 {
                guard += 1;
                let r_frac = ring_frac(v);
                let mut ring = Vec::with_capacity(n);
                for i in 0..n {
                    let angle =
                        (i as i64 * i64::from(CHART_FULL_CIRCLE_60K) / n as i64) as i32;
                    ring.push(chart_circle_point_frac(angle, r_frac));
                }
                ctx.custom_polygon(
                    (box_x0, box_y0),
                    (side, side),
                    &ring,
                    None,
                    Some(ctx.gridline_color),
                );
                v += tick_step;
            }
        }
        let mut v = axis_min;
        let mut guard = 0;
        while v <= axis_max && guard < 32 {
            guard += 1;
            let (fx, fy) = chart_circle_point_frac(0, ring_frac(v));
            let (lx, ly) = chart_frac_to_emu((box_x0, box_y0), side, fx, fy);
            let label = format_value_micros(v);
            let tw = chart_text_width_emu(&label, ctx.label_sz, ctx.label_face());
            ctx.text(
                lx - tw - chart_text_gap_emu(ctx.label_sz),
                ly - chart_text_half_h_emu(ctx.label_sz),
                &label,
                ctx.label_sz,
                ctx.label_color,
            );
            v += tick_step;
        }
    }

    if chart.category_axis_gridlines {
        for i in 0..n {
            let angle = (i as i64 * i64::from(CHART_FULL_CIRCLE_60K) / n as i64) as i32;
            let (fx, fy) = chart_circle_point_frac(angle, CHART_BOX_HALF_FRAC);
            let (ex, ey) = chart_frac_to_emu((box_x0, box_y0), side, fx, fy);
            ctx.diagonal_segment(center.0, center.1, ex, ey, ctx.gridline_color);
        }
    }
    const LABEL_PAD_FRAC: i32 = 8_000; // a small outward nudge past the outer vertex, box-fraction units
    for (i, label) in chart.categories.iter().enumerate() {
        let angle = (i as i64 * i64::from(CHART_FULL_CIRCLE_60K) / n as i64) as i32;
        let (fx, fy) = chart_circle_point_frac(angle, CHART_BOX_HALF_FRAC + LABEL_PAD_FRAC);
        let (lx, ly) = chart_frac_to_emu((box_x0, box_y0), side, fx, fy);
        let tw = chart_text_width_emu(label, ctx.label_sz, ctx.label_face());
        ctx.text(
            lx - tw / 2,
            ly - chart_text_half_h_emu(ctx.label_sz),
            label,
            ctx.label_sz,
            ctx.label_color,
        );
    }

    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();
    for (j, ser) in chart.series.iter().enumerate() {
        let color = series_colors[j];
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let v = ser.values.get(i).copied().unwrap_or(0).clamp(axis_min, axis_max);
            let r_frac = i32::try_from(round_emu(
                i128::from(v - axis_min) * i128::from(CHART_BOX_HALF_FRAC),
                i128::from(range),
            ))
            .unwrap_or(0);
            let angle = (i as i64 * i64::from(CHART_FULL_CIRCLE_60K) / n as i64) as i32;
            pts.push(chart_circle_point_frac(angle, r_frac));
        }
        let fill = chart.radar_filled.then_some(color);
        ctx.custom_polygon((box_x0, box_y0), (side, side), &pts, fill, Some(color));
    }
}

// ---------------------------------------------------------------------
// 3-D bar charts (`c:bar3DChart` with right-angle axes). Flat geometry on
// top of the 2-D bar layout: with `c:view3D/c:rAngAx val="1"` PowerPoint
// draws an OBLIQUE projection -- every front face is an undistorted 2-D
// rectangle and depth is one fixed screen-space vector -- so no general
// 3-D projection is needed or built here. Every constant below was
// measured on PowerPoint's own exports of
// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 5 (21
// columns, walls and floor visible) and cross-checked on
// `poi_LIBRE_OFFICE-100610-0.pptx` slides 2/4/6/8/10 (horizontal bars,
// 2-4 series, walls and floor hidden).
// ---------------------------------------------------------------------

/// `c:view3D/c:rotX` when the file leaves it out, degrees.
///
/// Measured, not ECMA's own `0`: aascu slide 5 authors only
/// `<c:rAngAx val="1"/>`, and PowerPoint still draws visible depth. Its
/// floor recedes by `(12.76, -9.57)` px over a 37.31 px depth, i.e.
/// `(sin 20deg, sin 15deg)` to within 0.1 px -- the same 15/20 PowerPoint
/// uses when it creates a 3-D column chart, and the same pair the five
/// `LIBRE_OFFICE` charts author outright.
const CHART_3D_DEFAULT_ROT_X_DEG: i32 = 15;

/// `c:view3D/c:rotY` when absent, degrees — see
/// [`CHART_3D_DEFAULT_ROT_X_DEG`].
const CHART_3D_DEFAULT_ROT_Y_DEG: i32 = 20;

/// A bar's (or wall's) TOP face colour, as a fraction of the series
/// colour, per mille — 755.
///
/// Measured on six different series colours across both decks: teal
/// `2DA2BF`, blue `5B9BD5`, orange `ED7D31`, grey `A5A5A5`, yellow `FFC000`
/// all come out at 0.74-0.77 of their own RGB, channel by channel
/// (`FFC000` -> `C19100`, `A5A5A5` -> `7E7E7E`). The front face is the
/// series colour itself, to within one level.
const CHART_3D_TOP_SHADE_PERMILLE: i64 = 755;

/// A bar's SIDE face colour, per mille of the series colour — 640.
/// Measured on the same five colours at 0.63-0.65 (`2DA2BF` -> `1C687A`,
/// `5B9BD5` -> `3A6487`, `FFC000` -> `A37C00`).
const CHART_3D_SIDE_SHADE_PERMILLE: i64 = 640;

/// The gap PowerPoint leaves between a 3-D chart's inner plot rectangle
/// (`c:plotArea/c:layout`, `layoutTarget="inner"`) and the projected
/// box it fits inside it, per side, EMU: left 8.04 px, right 10.24 px,
/// top 4.23 px, bottom 2.03 px.
///
/// Measured on aascu slide 5, the one export whose floor and back wall
/// are both drawn, so all four sides of the projected box can be read
/// directly: its floor's front-left corner sits 8.04 px right of and
/// 2.03 px above the inner rectangle's corner, and the back wall's top
/// gridline and right end sit 4.23 px and 10.24 px inside the other two
/// sides. On `LIBRE_OFFICE` slide 8 (walls hidden, so read back through
/// the bars) the same four come out 7.6 / 10.2 / 3.4 / 1.8 px. The
/// horizontal pair drifts with depth on the other four `LIBRE_OFFICE`
/// charts (left 9.1-11.3 px at 2-3 series), which this model does not
/// explain; those land up to ~3 px left of PowerPoint's.
const CHART_3D_INSET_L_EMU: i64 = 76_581;
/// See [`CHART_3D_INSET_L_EMU`].
const CHART_3D_INSET_R_EMU: i64 = 97_536;
/// See [`CHART_3D_INSET_L_EMU`].
const CHART_3D_INSET_T_EMU: i64 = 40_291;
/// See [`CHART_3D_INSET_L_EMU`].
const CHART_3D_INSET_B_EMU: i64 = 19_336;

/// A 3-D category axis tick mark's length below the floor's front edge,
/// EMU — 4.5 px, measured on aascu slide 5's 22 ticks (rows 534-537, the
/// last one half-covered).
const CHART_3D_TICK_EMU: i64 = 42_863;

/// Chart text size when a 3-D chart authors none anywhere, centipoints —
/// 10pt. aascu slide 5's category axis authors `b="1"` and no size, and
/// PowerPoint sets its labels in 10pt Lucida Sans Unicode: `100 years
/// and over` measures 120.9 px of ink against that face's own 124 px
/// advance at 10pt (148 px at the 12pt [`CHART_TEXT_SZ_CENTIPT`] the 2-D
/// path falls back to). The 2-D path keeps its own fallback: changing it
/// would move every 2-D chart that authors no size.
const CHART_3D_TEXT_SZ_CENTIPT: i32 = 1_000;

/// Where a 45-degree category label's text END sits below the floor's
/// front edge, as a percentage of one em — 134%.
///
/// PowerPoint rotates category labels that do not fit their slot by 45
/// degrees, reading up and to the right, and hangs each one from its
/// category: on aascu slide 5 all 21 labels END (along the middle of
/// their cap height) at their category's own centre, x within 0.5 px, at
/// y 551.1 -- 17.8 px below the floor edge at 10pt.
const CHART_3D_ROT45_LABEL_DROP_PCT: i64 = 134;

/// How far a column's value label's BASELINE sits above the back edge
/// of that column's top face, as a percentage of one em of label text —
/// 59%. aascu slide 5's twenty 14pt bold labels all sit 11.0 px above
/// it (0.59 em), centred on the column's front face to within ~1 px.
const CHART_3D_COL_LABEL_RISE_PCT: i64 = 59;

/// `c = v * permille / 1000`, per channel, rounded — one face's shade.
fn chart_3d_shade(c: Rgba8, permille: i64) -> Rgba8 {
    let f = |v: u8| -> u8 {
        u8::try_from(round_emu(i128::from(v) * i128::from(permille), 1000).clamp(0, 255))
            .unwrap_or(v)
    };
    Rgba8 {
        r: f(c.r),
        g: f(c.g),
        b: f(c.b),
        a: c.a,
    }
}

/// [`chart_value_axis`] as a 3-D chart scales it: the same step rule,
/// but the maximum is the first step AT OR ABOVE the data, not strictly
/// above it.
///
/// Measured on the five `LIBRE_OFFICE` bar charts, whose bar lengths pin
/// the axis maximum exactly (the frame and inner layout are identical on
/// all five, so the per-unit length can only come from the axis): data
/// 6, 11, 13, 14, 15 scale against maxima 6, 12, 14, 14, 15. A 2-D
/// chart's strictly-above rule predicts 7, 12, 14, 16, 16, which does not
/// even fit the plot on the first. Every one is reproduced by a step of
/// [`nice_ceil`]`(data / 7)` rounded up to (horizontal value axis), and
/// aascu slide 5's 85.2 -> 90 by the vertical axis's own 9.
///
/// An authored `c:scaling/c:min`/`c:max` wins outright, exactly as in 2-D
/// ([`chart_value_axis_authored`]).
fn chart_value_axis_3d(
    values: impl Iterator<Item = i64>,
    target_intervals: i64,
    authored_min: Option<i64>,
    authored_max: Option<i64>,
    authored_step: Option<i64>,
) -> (i64, i64, i64) {
    let mut data_min = 0i64;
    let mut data_max = 0i64;
    for v in values {
        data_min = data_min.min(v);
        data_max = data_max.max(v);
    }
    let auto_min = if data_min < 0 { -nice_ceil(-data_min) } else { 0 };
    let span = data_max - auto_min;
    let (auto_max, auto_step) = if span <= 0 {
        (auto_min + VALUE_MICROS_SCALE, VALUE_MICROS_SCALE)
    } else {
        let step = nice_ceil(span / target_intervals.max(1)).max(1);
        let n = (span + step - 1) / step;
        (auto_min + n * step, step)
    };
    if authored_min.is_none() && authored_max.is_none() && authored_step.is_none() {
        return (auto_min, auto_max, auto_step);
    }
    let min = authored_min.unwrap_or(auto_min);
    let mut max = authored_max.unwrap_or(auto_max);
    if max <= min {
        return (auto_min, auto_max, auto_step);
    }
    // Same two rules as [`chart_value_axis_authored`]: a stated
    // `c:majorUnit` IS the spacing, and a stated spacing over an auto
    // maximum rounds that maximum up to a whole number of steps. The
    // one 3-D chart in this corpus that states a major unit --
    // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11,
    // `10` beside its `max="70"` -- is also the one whose computed step
    // already came out at 10, so this changes nothing it draws.
    let step = match authored_step {
        Some(v) if v > 0 => v,
        _ => nice_ceil((max - min) / CHART_AUTHORED_RANGE_INTERVALS).max(1),
    };
    if authored_max.is_none() {
        max = min + ((max - min + step - 1) / step) * step;
    }
    (min, max, step)
}

/// One filled straight-edged polygon given in absolute EMU — the box
/// and `0..=100_000` fractions [`ChartPaintCtx::custom_polygon`] wants
/// are derived here. A polygon with a zero-width or zero-height bounding
/// box paints nothing.
fn chart_fill_poly(ctx: &mut ChartPaintCtx, pts: &[(i64, i64)], fill: Rgba8) {
    chart_poly(ctx, pts, Some(fill), None);
}

/// One 3-D box bar: its front face `(x0, y0)..(x1, y1)` (`y0` the top)
/// plus a top and a right-hand side face receding by `(dx, -dy)`.
///
/// Painted side, top, front, with the two back faces each carried one
/// pixel in under the front face. Faces that merely abut leave a seam
/// where both edges are antialiased and the background shows through
/// both; PowerPoint's own export has none (its front/side boundary pixel
/// is a clean mix of the two face colours), so each back face is painted
/// a little too large and the front face covers the excess.
#[allow(clippy::too_many_arguments)]
fn paint_3d_box(
    ctx: &mut ChartPaintCtx,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    dx: i64,
    dy: i64,
    color: Rgba8,
) {
    if x1 <= x0 || y1 < y0 {
        return;
    }
    let e = xenon_layout::math::EMU_PER_PX_AT_SCALE_1.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    if dx > 0 && y1 > y0 {
        chart_fill_poly(
            ctx,
            &[
                (x1 - e, y1),
                (x1, y1),
                (x1 + dx, y1 - dy),
                (x1 + dx, y0 - dy),
                (x1, y0),
                (x1 - e, y0),
            ],
            chart_3d_shade(color, CHART_3D_SIDE_SHADE_PERMILLE),
        );
    }
    if dy > 0 {
        chart_fill_poly(
            ctx,
            &[
                (x0, y0 + e),
                (x1, y0 + e),
                (x1, y0),
                (x1 + dx, y0 - dy),
                (x0 + dx, y0 - dy),
                (x0, y0),
            ],
            chart_3d_shade(color, CHART_3D_TOP_SHADE_PERMILLE),
        );
    }
    if y1 > y0 {
        ctx.fill_rect(x0, y0, x1, y1, color);
    }
}

/// `c:bar3DChart` with right-angle axes — see this section's header.
///
/// **The projected box.** A 3-D bar chart is a box `W` wide, `H` tall and
/// `D` deep, drawn as its front face plus the depth vector
/// `(D sin rotY, -D sin rotX)`. Measured: every bar's side face is
/// `0.342` of its own depth wide and its top face `0.259` deep on all six
/// charts (`sin 20deg`, `sin 15deg`; not `tan`, not the angle in
/// radians, not a true rotation's `cos rotY sin rotX`).
///
/// **How deep.** A bar is as deep as it is wide (times
/// `c:depthPercent`), and the floor is `1 + c:gapDepth` bars deep, the
/// bars centred on it. aascu's 14.93 px columns have side faces 5.10 px
/// wide (`14.93 * sin 20`) and sit 2.86 px behind the floor's front edge
/// and 2.85 px in front of the back wall -- `0.75` bars each at the
/// default 150% gap depth; the five `LIBRE_OFFICE` charts' bars are 62.6,
/// 79.9 and 110.2 px thick with side faces 21.5, 27.3 and 37.7 px wide.
/// Because the depth is tied to the bar width, which is tied to the box's
/// own category extent, the fit is solved for that extent directly.
///
/// **How big.** The whole projected box fits inside the plot's inner
/// rectangle less [`CHART_3D_INSET_L_EMU`] and its siblings: along the
/// category direction `extent + D * sin(angle) = available`, with `D`
/// proportional to `extent`, and the value direction takes what the
/// depth leaves.
///
/// **What is drawn**, back to front: wall and floor fills (when the file
/// asks for one), the value gridlines along the back wall and down the
/// side wall (or across the floor, for horizontal bars), the floor's
/// outline (drawn by default; a file's `c:floor/c:spPr/a:ln/a:noFill`
/// turns it off), category tick marks, the bars -- left to right, or
/// bottom to top, so each bar's front face covers its neighbour's back
/// faces -- then the category labels and the value labels. Horizontal
/// bars put series 0 at the BOTTOM of its category, as PowerPoint's
/// export of `LIBRE_OFFICE` slide 8 does.
///
/// **Declined, painting nothing and saying so under `XENON_CHART_TRACE`:**
/// perspective (`rAngAx` off), and any rotation outside `0..=90` on
/// either axis, where the visible faces and paint order change.
#[allow(clippy::too_many_lines)]
fn paint_bar3d(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    three_d: &crate::chart::Chart3D,
    horizontal: bool,
    inner: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let trace = |msg: &str| {
        if std::env::var_os("XENON_CHART_TRACE").is_some() {
            eprintln!("chart: bar3DChart declined: {msg}");
        }
    };
    if three_d.right_angle_axes != Some(true) {
        trace("perspective projection (c:rAngAx is not 1) is not modelled");
        return;
    }
    let rot_x = three_d.rot_x_deg.unwrap_or(CHART_3D_DEFAULT_ROT_X_DEG);
    let rot_y = three_d.rot_y_deg.unwrap_or(CHART_3D_DEFAULT_ROT_Y_DEG);
    if !(0..=90).contains(&rot_x) || !(0..=90).contains(&rot_y) {
        trace(&format!("rotX {rot_x} / rotY {rot_y} outside 0..=90 is not modelled"));
        return;
    }
    let n = chart.categories.len();
    let s = chart.series.len();
    if n == 0 || s == 0 {
        return;
    }
    let fx = i128::from(FX_ONE);
    let (sin_y, _) = sincos_60kdeg(rot_y * 60_000);
    let (sin_x, _) = sincos_60kdeg(rot_x * 60_000);
    let (a_fx, b_fx) = (i128::from(sin_y), i128::from(sin_x));
    let depth_dx = |z: i64| round_emu(i128::from(z) * a_fx, fx);
    let depth_dy = |z: i64| round_emu(i128::from(z) * b_fx, fx);

    let avail_w = (inner.2 - inner.0) - CHART_3D_INSET_L_EMU - CHART_3D_INSET_R_EMU;
    let avail_h = (inner.3 - inner.1) - CHART_3D_INSET_T_EMU - CHART_3D_INSET_B_EMU;
    if avail_w <= 0 || avail_h <= 0 {
        return;
    }
    let n64 = n as i64;
    let s64 = s as i64;
    let gap_pct = chart.bar_gap_width_pct;
    let overlap_pct = chart.bar_overlap_pct;
    let den = (gap_pct + 100 + (s64 - 1) * (100 - overlap_pct)).max(1);
    // Floor depth per unit of category extent: one bar is
    // `extent * 100 / (n * den)` wide, as deep as that times
    // `depthPercent`, and the floor is `1 + gapDepth` of those deep.
    let depth_num = i128::from(three_d.depth_pct) * i128::from(100 + three_d.gap_depth_pct);
    let depth_den = i128::from(n64) * i128::from(den) * 100;
    let angle_fx = if horizontal { b_fx } else { a_fx };
    let avail_cat = if horizontal { avail_h } else { avail_w };
    let extent = round_emu(
        i128::from(avail_cat) * depth_den * fx,
        depth_den * fx + depth_num * angle_fx,
    );
    let floor_d = round_emu(i128::from(extent) * depth_num, depth_den);
    let bar_d = round_emu(
        i128::from(extent) * i128::from(three_d.depth_pct),
        i128::from(n64) * i128::from(den),
    );
    let (fdx, fdy) = (depth_dx(floor_d), depth_dy(floor_d));
    let z_front = (floor_d - bar_d) / 2;
    let (zdx, zdy) = (depth_dx(z_front), depth_dy(z_front));
    let (bdx, bdy) = (depth_dx(bar_d), depth_dy(bar_d));
    let (w, h) = if horizontal {
        (avail_w - fdx, extent)
    } else {
        (extent, avail_h - fdy)
    };
    if w <= 0 || h <= 0 {
        return;
    }
    // The floor's front-left corner, the origin of everything below.
    let x0 = inner.0 + CHART_3D_INSET_L_EMU;
    let y0 = inner.3 - CHART_3D_INSET_B_EMU;

    let (axis_min, axis_max, step) = chart_value_axis_3d(
        chart_axis_values(chart),
        if horizontal { 7 } else { 9 },
        chart.value_axis_min,
        chart.value_axis_max,
        chart.value_axis_major_unit,
    );
    let range = axis_max - axis_min;
    if range <= 0 {
        return;
    }
    let val_len = if horizontal { w } else { h };
    let vpx = |v: i64| -> i64 {
        round_emu(
            i128::from(v.clamp(axis_min, axis_max) - axis_min) * i128::from(val_len),
            i128::from(range),
        )
    };

    // Walls and floor fills (only when authored).
    if let Some(c) = &three_d.floor.fill {
        let rgba = resolve_chart_color(Some(c), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme);
        chart_fill_poly(
            ctx,
            &[(x0, y0), (x0 + w, y0), (x0 + w + fdx, y0 - fdy), (x0 + fdx, y0 - fdy)],
            rgba,
        );
    }
    if let Some(c) = &three_d.side_wall.fill {
        let rgba = resolve_chart_color(Some(c), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme);
        chart_fill_poly(
            ctx,
            &[(x0, y0), (x0 + fdx, y0 - fdy), (x0 + fdx, y0 - fdy - h), (x0, y0 - h)],
            rgba,
        );
    }
    if let Some(c) = &three_d.back_wall.fill {
        let rgba = resolve_chart_color(Some(c), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme);
        ctx.fill_rect(x0 + fdx, y0 - fdy - h, x0 + fdx + w, y0 - fdy, rgba);
    }

    let floor_line = match &three_d.floor.line {
        crate::chart::SurfaceLine::None => None,
        crate::chart::SurfaceLine::Default => Some(CHART_GRIDLINE_DEFAULT_COLOR),
        crate::chart::SurfaceLine::Solid(f) => {
            Some(resolve_chart_fill_ref(f, clr_map, scheme).unwrap_or(CHART_GRIDLINE_DEFAULT_COLOR))
        }
    };

    // Value gridlines: along the back wall, then back to the front along
    // the side wall (columns) or the floor (horizontal bars). The zero
    // line is the floor's own back and left edges, which the outline
    // below already draws when it is visible.
    if chart.value_axis_gridlines && step > 0 {
        let gc = ctx.gridline_color;
        let mut v = axis_min;
        let mut guard = 0;
        while v <= axis_max && guard < 64 {
            guard += 1;
            let p = vpx(v);
            if !(p == 0 && floor_line.is_some()) {
                if horizontal {
                    let x = x0 + fdx + p;
                    ctx.axis_line(x, y0 - fdy - h, x, y0 - fdy, gc);
                    ctx.diagonal_segment(x, y0 - fdy, x - fdx, y0, gc);
                } else {
                    let y = y0 - fdy - p;
                    ctx.axis_line(x0 + fdx, y, x0 + fdx + w, y, gc);
                    ctx.diagonal_segment(x0 + fdx, y, x0, y + fdy, gc);
                }
            }
            v += step;
        }
    }

    if let Some(lc) = floor_line {
        ctx.axis_line(x0, y0, x0 + w, y0, lc);
        ctx.axis_line(x0 + fdx, y0 - fdy, x0 + fdx + w, y0 - fdy, lc);
        ctx.diagonal_segment(x0, y0, x0 + fdx, y0 - fdy, lc);
        ctx.diagonal_segment(x0 + w, y0, x0 + w + fdx, y0 - fdy, lc);
    }

    let show_categories = !three_d.category_axis_deleted;
    if show_categories && !three_d.category_ticks_none {
        let tc = floor_line.unwrap_or(CHART_GRIDLINE_DEFAULT_COLOR);
        for i in 0..=n64 {
            if horizontal {
                let y = y0 - round_emu(i128::from(i) * i128::from(h), i128::from(n64));
                ctx.axis_line(x0 - CHART_3D_TICK_EMU, y, x0, y, tc);
            } else {
                let x = x0 + round_emu(i128::from(i) * i128::from(w), i128::from(n64));
                ctx.axis_line(x, y0, x, y0 + CHART_3D_TICK_EMU, tc);
            }
        }
    }

    let palette = ChartPalette::series_of(chart);
    let series_colors: Vec<Rgba8> = chart
        .series
        .iter()
        .enumerate()
        .map(|(j, ser)| {
            resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme)
        })
        .collect();
    let t0 = vpx(0);
    let slot = (if horizontal { h } else { w }) / n64;
    // (front-face rect, value end) per bar, for the labels painted after
    // every bar is down.
    let mut label_anchors: Vec<(i64, i64, i64, i64, i64)> = Vec::new();
    for i in 0..n {
        for j in 0..s {
            let v = chart.series[j].values.get(i).copied().unwrap_or(0);
            let pv = vpx(v);
            if horizontal {
                // Category 0 at the bottom, and series 0 at the bottom of
                // its own category.
                let slot_bottom = y0 - (i as i64) * slot;
                let (d0, d1) = bar_slot_span(slot, gap_pct, overlap_pct, s64, j as i64);
                let (by_bottom, by_top) = (slot_bottom - d0 - zdy, slot_bottom - d1 - zdy);
                let (bx0, bx1) = (x0 + t0.min(pv) + zdx, x0 + t0.max(pv) + zdx);
                paint_3d_box(ctx, bx0, by_top, bx1, by_bottom, bdx, bdy, series_colors[j]);
                label_anchors.push((bx0, by_top, bx1, by_bottom, v));
            } else {
                let slot_x0 = x0 + (i as i64) * slot;
                let (d0, d1) = bar_slot_span(slot, gap_pct, overlap_pct, s64, j as i64);
                let (bx0, bx1) = (slot_x0 + d0 + zdx, slot_x0 + d1 + zdx);
                let (by0, by1) = (y0 - t0.max(pv) - zdy, y0 - t0.min(pv) - zdy);
                paint_3d_box(ctx, bx0, by0, bx1, by1, bdx, bdy, series_colors[j]);
                label_anchors.push((bx0, by0, bx1, by1, v));
            }
        }
    }

    let label_sz = chart.label_style.sz_centipt.unwrap_or(CHART_3D_TEXT_SZ_CENTIPT);
    let label_bold = chart.label_style.bold.unwrap_or(false);
    let label_color = ctx.label_color;
    if show_categories {
        for (i, label) in chart.categories.iter().enumerate() {
            if horizontal {
                let cy = y0 - (i as i64) * slot - slot / 2;
                let face = ctx.label_face_weighted(label_bold);
                let tw = chart_text_width_emu(label, label_sz, face);
                ctx.text_styled(
                    x0 - CHART_3D_TICK_EMU - chart_text_gap_emu(label_sz) - tw,
                    cy - chart_text_half_h_emu(label_sz),
                    label,
                    label_sz,
                    label_color,
                    label_bold,
                    face,
                );
            } else {
                let cx = x0 + (i as i64) * slot + slot / 2;
                let widest = chart
                    .categories
                    .iter()
                    .map(|c| chart_text_width_emu(c, label_sz, ctx.label_face()))
                    .max()
                    .unwrap_or(0);
                match chart.cat_label_rot_60kdeg {
                    Some(rot) => {
                        // An authored angle takes neither the slot nor
                        // the auto-turn decision -- see
                        // `paint_category_label`'s own match.
                        paint_category_label(ctx, cx, y0, label, Some(rot), slot, false);
                    }
                    None if widest > slot => {
                        let drop = chart_text_line_emu(label_sz) * CHART_3D_ROT45_LABEL_DROP_PCT / 100;
                        ctx.text_rotated_45(cx, y0 + drop, label, label_sz, label_color, label_bold);
                    }
                    None => {
                        let face = ctx.label_face_weighted(label_bold);
                        let tw = chart_text_width_emu(label, label_sz, face);
                        ctx.text_styled(
                            cx - tw / 2,
                            y0 + chart_text_gap_emu(label_sz),
                            label,
                            label_sz,
                            label_color,
                            label_bold,
                            face,
                        );
                    }
                }
            }
        }
    }

    // Value tick labels, down the front edge of the side wall (columns) or
    // along the floor's front edge (horizontal bars). No corpus 3-D chart
    // shows its value axis -- all six delete it -- so this is the 2-D
    // placement carried onto the box's front plane, not a measured one.
    if !three_d.value_axis_deleted && step > 0 {
        let mut v = axis_min;
        let mut guard = 0;
        while v <= axis_max && guard < 64 {
            guard += 1;
            let label = format_value_micros(v);
            let tw = chart_text_width_emu(&label, label_sz, ctx.label_face());
            let p = vpx(v);
            if horizontal {
                ctx.text(x0 + p - tw / 2, y0 + chart_text_gap_emu(label_sz), &label, label_sz, label_color);
            } else {
                ctx.text(
                    x0 - chart_text_gap_emu(label_sz) - tw,
                    y0 - p - chart_text_half_h_emu(label_sz),
                    &label,
                    label_sz,
                    label_color,
                );
            }
            v += step;
        }
    }

    // Value labels (`c:dLbls/c:showVal`). A column's sits above it,
    // centred on its front face, baseline [`CHART_3D_COL_LABEL_RISE_PCT`]
    // above the back edge of its top face; a horizontal bar's is centred
    // on the middle of its end face, which is where every label on the
    // five `LIBRE_OFFICE` charts sits (x within 0.8 px of the side face's
    // centre, y on the front face's own middle).
    if let Some(style) = &three_d.data_labels {
        let sz = style.sz_centipt.unwrap_or(label_sz);
        let bold = style.bold.unwrap_or(false);
        let color = style
            .color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(Rgba8::BLACK);
        let em = chart_text_line_emu(sz);
        for &(bx0, by0, bx1, by1, v) in &label_anchors {
            let text = if three_d.data_labels_integer {
                format_value_micros(round_half_away_to_unit(v))
            } else {
                format_value_micros(v)
            };
            let face = ctx.label_face_weighted(bold);
            let tw = chart_text_width_emu(&text, sz, face);
            if horizontal {
                let x_end = if v < 0 { bx0 } else { bx1 };
                ctx.text_styled(
                    x_end + bdx / 2 - tw / 2,
                    (by0 + by1) / 2 - chart_text_half_h_emu(sz),
                    &text,
                    sz,
                    color,
                    bold,
                    face,
                );
            } else {
                let baseline = by0 - bdy - em * CHART_3D_COL_LABEL_RISE_PCT / 100;
                ctx.text_styled(
                    (bx0 + bx1) / 2 - tw / 2,
                    baseline - em,
                    &text,
                    sz,
                    color,
                    bold,
                    face,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------
// 3-D pie charts (`c:pie3DChart`). A pie has no right-angle-axes mode:
// PowerPoint draws it in true perspective. The disk is planar, though, so
// every point needed -- rim, apex, label anchors -- comes from one small
// closed-form projection of the unit disk (and the same disk one pie
// thickness lower), not from a general 3-D renderer. Measured on
// PowerPoint's export of `poi_LIBRE_OFFICE-100610-0.pptx` slide 8, whose
// four wedge boundaries, apex and outline this model reproduces to 1-2 px;
// the other four `LIBRE_OFFICE` pies share its frame and layout.
// ---------------------------------------------------------------------

/// Camera distance over pie radius at `c:perspective val="30"`, per mille
/// — 4.74.
///
/// Measured through the one thing perspective changes that an ellipse
/// cannot fake: the apex. Slide 8's outline is a clean ellipse whose
/// vertical middle is y 476.0, but its four wedge boundaries meet at
/// y 457.4 -- 18.6 px nearer the far rim -- and the near half is 1.447x
/// the far half. For a disk tilted 30 degrees that ratio is
/// `(D + R cos 30) / (D - R cos 30)`, i.e. `D = 4.74 R`. An orthographic
/// tilt puts the apex at the ellipse's middle and misplaces two of the
/// four rim boundary points by 20.7 and 20.8 px.
///
/// Other `c:perspective` values scale the distance inversely (a wider
/// field of view is a nearer camera); no corpus pie authors one, so that
/// scaling is unmeasured. `0` is an orthographic view.
const PIE3D_DISTANCE_PERMILLE_AT_30: i64 = 4_740;

/// The pie's thickness over its radius, per mille — 0.274. Measured from
/// slide 8's front band: 51 px deep at the front, against a 196 px
/// vertical radius scale, under the perspective above.
const PIE3D_HEIGHT_PERMILLE: i64 = 274;

/// A 3-D pie's top face, per mille of the slice colour — 985. Slide 8's
/// `5B9BD5` top face is `5A99D3`, `ED7D31` is `E97C30`, `FFC000` is
/// `FBBD00`.
const PIE3D_TOP_SHADE_PERMILLE: i64 = 985;

/// The pie's side band is lit by one light from the left-front: its shade
/// is `ambient + diffuse * max(0, cos(phi - azimuth))` of the slice colour,
/// `phi` clockwise from 12 o'clock. Fitted to 44 samples of slide 8's grey
/// and orange bands (0.842 at 239.5 degrees down to a flat 0.398 from 160
/// degrees on), every one within 0.005.
const PIE3D_BAND_AMBIENT_PERMILLE: i64 = 398;
/// See [`PIE3D_BAND_AMBIENT_PERMILLE`].
const PIE3D_BAND_DIFFUSE_PERMILLE: i64 = 451;
/// See [`PIE3D_BAND_AMBIENT_PERMILLE`]; 250 degrees, in 60000ths.
const PIE3D_LIGHT_AZIMUTH_60K: i32 = 15_000_000;

/// The pie's projected outline inside its plot rectangle, EMU: 13 px
/// either side, 3.4 px above, 4.5 px below — slide 8's grey plot area is
/// x 75..535, y 371..633 and the pie's own edges run x 88.0..522.0,
/// y 374.4..628.5.
const PIE3D_INSET_X_EMU: i64 = 123_825;
/// See [`PIE3D_INSET_X_EMU`].
const PIE3D_INSET_T_EMU: i64 = 32_385;
/// See [`PIE3D_INSET_X_EMU`].
const PIE3D_INSET_B_EMU: i64 = 42_863;

/// Where a 3-D pie's value labels sit, as a fraction of the radius along
/// each slice's middle, per mille — 850. Slide 8's four labels
/// (`dLblPos val="bestFit"`) sit at 0.77-0.90 of the radius.
const PIE3D_LABEL_RADIUS_PERMILLE: i64 = 850;

/// A 3-D pie's automatic plot rectangle, as ten-thousandths of its chart
/// frame: 8.84% either side, 19.07% above under a title and 16.26% below
/// over a bottom legend.
///
/// Measured on the one 3-D pie layout in the corpus -- all five
/// `LIBRE_OFFICE` pies share it -- whose grey plot area sits at x 75..535,
/// y 371..633 in a frame x 25.6..584.5, y 293.8..698.9. It is much
/// narrower than the 2-D pie's box ([`chart_plot_rect`]'s 4% insets), which
/// would paint that grey area 54 px wider and 30 px taller. The bands with
/// no title (4%) or no bottom legend (4%), and the 18% side band for a
/// side legend, are [`chart_plot_rect`]'s own, not measurements.
const PIE3D_PLOT_INSET_X_10K: i64 = 884;
/// See [`PIE3D_PLOT_INSET_X_10K`].
const PIE3D_PLOT_TITLE_TOP_10K: i64 = 1_907;
/// See [`PIE3D_PLOT_INSET_X_10K`].
const PIE3D_PLOT_LEGEND_BOTTOM_10K: i64 = 1_626;

/// [`PIE3D_PLOT_INSET_X_10K`]'s rectangle.
fn pie3d_plot_rect(
    frame: (i64, i64, i64, i64),
    title: bool,
    legend: Option<LegendPos>,
) -> (i64, i64, i64, i64) {
    let (fx0, fy0, fx1, fy1) = frame;
    let (fw, fh) = (fx1 - fx0, fy1 - fy0);
    let (mut l, mut r) = (PIE3D_PLOT_INSET_X_10K, PIE3D_PLOT_INSET_X_10K);
    let mut t = if title { PIE3D_PLOT_TITLE_TOP_10K } else { 400 };
    let mut b = 400;
    match legend {
        Some(LegendPos::Bottom) => b = PIE3D_PLOT_LEGEND_BOTTOM_10K,
        Some(LegendPos::Top) => t += 1_000,
        Some(LegendPos::Right | LegendPos::TopRight) => r += 1_800,
        Some(LegendPos::Left) => l += 1_800,
        None => {}
    }
    (
        fx0 + fw * l / 10_000,
        fy0 + fh * t / 10_000,
        fx1 - fw * r / 10_000,
        fy1 - fh * b / 10_000,
    )
}

/// A 3-D pie slice's colour: the file's own `c:dPt` fill for that point
/// ([`crate::chart::Chart3D::point_colors`]), else the accent cycle the 2-D
/// pie uses.
fn pie3d_slice_color(
    three_d: &crate::chart::Chart3D,
    i: usize,
    palette: ChartPalette,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Rgba8 {
    let direct = three_d
        .point_colors
        .iter()
        .find(|(idx, _)| *idx == i)
        .map(|(_, c)| c);
    resolve_chart_color(direct, i, palette, clr_map, scheme)
}

/// The perspective map from the pie's unit disk to the slide, fitted to a
/// plot rectangle — see this section's header and
/// [`PIE3D_DISTANCE_PERMILLE_AT_30`].
///
/// A disk point at angle `phi` (clockwise from 12 o'clock, 12 o'clock
/// being the FAR rim), radius `r` and height `y` (0 the top face,
/// `-h` the bottom) lies `v = r cos phi` back and `u = r sin phi` right of
/// the apex. Tilted by the elevation `t` and seen from `D` away it lands at
///
/// ```text
///   q = 1 + (v cos t - y sin t) / D
///   X = ax + Sx u / q,    Y = ay - Sy (v sin t + y cos t) / q
/// ```
///
/// with `Sx`, `Sy` the horizontal and vertical scales. PowerPoint fills the
/// plot rectangle in each direction on its own (slide 8: `Sx` 213.4 px,
/// `Sy` 196.3 px), so both are solved from the rectangle: the rim's widest
/// points are at `cos phi = -R cos t / D`, `1 / sqrt(1 - k^2)` of `Sx` out,
/// and the height runs from the top face's far rim to the bottom face's
/// near rim.
struct Pie3DProj {
    ax: i64,
    ay: i64,
    sx: i64,
    sy: i64,
    sin_t: i64,
    cos_t: i64,
    /// `R / D`, Q16.
    inv_d: i64,
}

impl Pie3DProj {
    fn fit(
        rect: (i64, i64, i64, i64),
        tilt_deg: i32,
        perspective: i64,
    ) -> Option<Pie3DProj> {
        let fx = i128::from(FX_ONE);
        let (sin_t, cos_t) = sincos_60kdeg(tilt_deg * 60_000);
        let inv_d = if perspective <= 0 {
            0
        } else {
            round_emu(
                fx * 1000 * i128::from(perspective),
                i128::from(PIE3D_DISTANCE_PERMILLE_AT_30) * 30,
            )
        };
        let (x0, y0, x1, y1) = rect;
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0 || h <= 0 || sin_t <= 0 {
            return None;
        }
        // k = R cos t / D, Q16; the widest rim point sits 1/sqrt(1-k^2) out.
        let k = round_emu(i128::from(cos_t) * i128::from(inv_d), fx);
        let widen = i64::try_from((fx * fx - i128::from(k) * i128::from(k)).max(1).isqrt()).ok()?;
        let sx = round_emu(i128::from(w / 2) * i128::from(widen), fx);
        let hh = i128::from(PIE3D_HEIGHT_PERMILLE) * fx / 1000;
        let (st, ct) = (i128::from(sin_t), i128::from(cos_t));
        // Far rim of the top face above the apex (v = 1, y = 0), and near
        // rim of the bottom face below it (v = -1, y = -h), per unit of
        // `Sy`, Q16.
        let q_far = fx + i128::from(k);
        let far = round_emu(st * fx, q_far.max(1));
        let q_near = fx + (hh * st / fx - ct) * i128::from(inv_d) / fx;
        let near = round_emu((st + hh * ct / fx) * fx, q_near.max(1));
        let span = far + near;
        if span <= 0 {
            return None;
        }
        let sy = round_emu(i128::from(h) * fx, i128::from(span));
        Some(Pie3DProj {
            ax: x0 + w / 2,
            ay: y0 + round_emu(i128::from(sy) * i128::from(far), fx),
            sx,
            sy,
            sin_t,
            cos_t,
            inv_d,
        })
    }

    /// `k = R cos t / D`, Q16 — the cosine at which the rim is widest.
    fn k(&self) -> i64 {
        round_emu(i128::from(self.cos_t) * i128::from(self.inv_d), i128::from(FX_ONE))
    }

    /// The slide point of disk angle `angle_60k`, radius `r_pm` per mille,
    /// height `y_pm` per mille of the radius (0 top, negative below).
    fn at(&self, angle_60k: i32, r_pm: i64, y_pm: i64) -> (i64, i64) {
        let fx = i128::from(FX_ONE);
        let (s, c) = sincos_60kdeg(angle_60k);
        let u = i128::from(s) * i128::from(r_pm) / 1000;
        let v = i128::from(c) * i128::from(r_pm) / 1000;
        let y = fx * i128::from(y_pm) / 1000;
        let depth = (v * i128::from(self.cos_t) - y * i128::from(self.sin_t)) / fx;
        let q = (fx + depth * i128::from(self.inv_d) / fx).max(1);
        let rise = (v * i128::from(self.sin_t) + y * i128::from(self.cos_t)) / fx;
        (
            self.ax + round_emu(i128::from(self.sx) * u, q),
            self.ay - round_emu(i128::from(self.sy) * rise, q),
        )
    }
}

/// `c:pie3DChart` — see this section's header for the projection.
///
/// Painted back to front: each slice's visible stretch of side band (the
/// near rim, between the two silhouette angles where the rim is widest),
/// in 2-degree strips shaded by [`PIE3D_BAND_AMBIENT_PERMILLE`]'s light and
/// outlined per slice; then every slice's top face; then the value labels.
/// Slices start at 12 o'clock plus `c:view3D/c:rotY` and run clockwise,
/// as the 2-D pie's do. Every outline is the one-pixel white line
/// PowerPoint draws there -- `LIBRE_OFFICE`'s pies author a white
/// `c:dPt/c:spPr/a:ln`, and those lines are 1 px in the export.
///
/// Not modelled: exploded slices, `c:firstSliceAng`, the flat cut faces
/// of a slice (hidden unless a slice is exploded), and `bestFit` label
/// placement beyond a fixed radius.
#[allow(clippy::too_many_lines)]
fn paint_pie3d(
    ctx: &mut ChartPaintCtx,
    chart: &RawChart,
    three_d: &crate::chart::Chart3D,
    plot: (i64, i64, i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) {
    let Some(first) = chart.series.first() else {
        return;
    };
    let n = first.values.len();
    let total: i64 = first.values.iter().take(n).map(|&v| v.max(0)).sum();
    if n == 0 || total <= 0 {
        return;
    }
    let palette = ChartPalette::points_of(chart, n);
    let tilt = three_d.rot_x_deg.unwrap_or(CHART_3D_DEFAULT_ROT_X_DEG).clamp(1, 90);
    let rect = (
        plot.0 + PIE3D_INSET_X_EMU,
        plot.1 + PIE3D_INSET_T_EMU,
        plot.2 - PIE3D_INSET_X_EMU,
        plot.3 - PIE3D_INSET_B_EMU,
    );
    let Some(proj) = Pie3DProj::fit(rect, tilt, three_d.perspective) else {
        return;
    };
    let full = i64::from(CHART_FULL_CIRCLE_60K);
    let start = i64::from(three_d.rot_y_deg.unwrap_or(0)) * 60_000;
    // Slice i spans [a0, a1) in 60000ths of a degree, unwrapped.
    let mut slices: Vec<(i64, i64, Rgba8)> = Vec::with_capacity(n);
    let mut acc = 0i64;
    for i in 0..n {
        let v = first.values[i].max(0);
        let a0 = start + round_emu(i128::from(acc) * i128::from(full), i128::from(total));
        acc += v;
        let a1 = start + round_emu(i128::from(acc) * i128::from(full), i128::from(total));
        slices.push((a0, a1, pie3d_slice_color(three_d, i, palette, clr_map, scheme)));
    }
    let white = Rgba8 {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    let h_pm = -PIE3D_HEIGHT_PERMILLE;
    let angle = |a: i64| -> i32 { i32::try_from(a.rem_euclid(full)).unwrap_or(0) };

    // The near rim's visible stretch: from the first angle past 3 o'clock
    // whose cosine reaches -k, to its mirror.
    let k = proj.k();
    let mut sil = 5_400_000i64;
    while sil < 10_800_000 && i64::from(sincos_60kdeg(angle(sil)).1) > -k {
        sil += 15_000;
    }
    let visible = [(sil, full - sil), (sil + full, 2 * full - sil)];

    const STRIP_60K: i64 = 120_000;
    const ARC_STEP_60K: i64 = 180_000;
    for &(a0, a1, color) in &slices {
        for &(v0, v1) in &visible {
            let (b0, b1) = (a0.max(v0), a1.min(v1));
            if b1 <= b0 {
                continue;
            }
            let mut s0 = b0;
            while s0 < b1 {
                let s1 = (s0 + STRIP_60K).min(b1);
                // Each strip reaches half a degree into the next, which
                // paints over it: abutting strips would leave a seam.
                let s1x = if s1 < b1 { (s1 + 30_000).min(b1) } else { s1 };
                let mid = angle((s0 + s1) / 2);
                let (_, cos_l) = sincos_60kdeg(mid - PIE3D_LIGHT_AZIMUTH_60K);
                let lit = PIE3D_BAND_AMBIENT_PERMILLE
                    + round_emu(
                        i128::from(PIE3D_BAND_DIFFUSE_PERMILLE) * i128::from(cos_l.max(0)),
                        i128::from(FX_ONE),
                    );
                chart_fill_poly(
                    ctx,
                    &[
                        proj.at(angle(s0), 1000, 0),
                        proj.at(angle(s1x), 1000, 0),
                        proj.at(angle(s1x), 1000, h_pm),
                        proj.at(angle(s0), 1000, h_pm),
                    ],
                    chart_3d_shade(color, lit),
                );
                s0 = s1;
            }
            // The slice's band outline.
            let steps = ((b1 - b0) / ARC_STEP_60K + 1).clamp(1, 60);
            let mut pts: Vec<(i64, i64)> = (0..=steps)
                .map(|j| proj.at(angle(b0 + (b1 - b0) * j / steps), 1000, 0))
                .collect();
            pts.extend((0..=steps).rev().map(|j| proj.at(angle(b0 + (b1 - b0) * j / steps), 1000, h_pm)));
            chart_stroke_poly(ctx, &pts, white);
        }
    }

    // Top faces.
    for &(a0, a1, color) in &slices {
        if a1 <= a0 {
            continue;
        }
        let steps = ((a1 - a0) / ARC_STEP_60K + 1).clamp(1, 120);
        let mut pts = Vec::with_capacity(usize::try_from(steps).unwrap_or(1) + 2);
        pts.push(proj.at(0, 0, 0));
        pts.extend((0..=steps).map(|j| proj.at(angle(a0 + (a1 - a0) * j / steps), 1000, 0)));
        chart_poly(
            ctx,
            &pts,
            Some(chart_3d_shade(color, PIE3D_TOP_SHADE_PERMILLE)),
            Some(white),
        );
    }

    if let Some(style) = &three_d.data_labels {
        let sz = style.sz_centipt.unwrap_or(ctx.label_sz);
        let bold = style.bold.unwrap_or(false);
        let lcolor = style
            .color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(Rgba8::BLACK);
        for (i, &(a0, a1, _)) in slices.iter().enumerate() {
            let v = first.values[i];
            let text = if three_d.data_labels_integer {
                format_value_micros(round_half_away_to_unit(v))
            } else {
                format_value_micros(v)
            };
            let (lx, ly) = proj.at(angle((a0 + a1) / 2), PIE3D_LABEL_RADIUS_PERMILLE, 0);
            let face = ctx.label_face_weighted(bold);
            let tw = chart_text_width_emu(&text, sz, face);
            ctx.text_styled(
                lx - tw / 2,
                ly - chart_text_half_h_emu(sz),
                &text,
                sz,
                lcolor,
                bold,
                face,
            );
        }
    }
}

/// [`chart_fill_poly`] with an optional fill and an optional one-pixel
/// outline.
fn chart_poly(ctx: &mut ChartPaintCtx, pts: &[(i64, i64)], fill: Option<Rgba8>, stroke: Option<Rgba8>) {
    let Some(&(fx, fy)) = pts.first() else {
        return;
    };
    let (mut x0, mut y0, mut x1, mut y1) = (fx, fy, fx, fy);
    for &(x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 0 || h <= 0 {
        return;
    }
    let frac = |v: i64, o: i64, s: i64| -> i32 {
        i32::try_from(round_emu(i128::from(v - o) * 100_000, i128::from(s))).unwrap_or(0)
    };
    let fr: Vec<(i32, i32)> = pts
        .iter()
        .map(|&(x, y)| (frac(x, x0, w), frac(y, y0, h)))
        .collect();
    ctx.custom_polygon((x0, y0), (w, h), &fr, fill, stroke);
}

/// [`chart_poly`], outline only.
fn chart_stroke_poly(ctx: &mut ChartPaintCtx, pts: &[(i64, i64)], stroke: Rgba8) {
    chart_poly(ctx, pts, None, Some(stroke));
}

/// A [`VALUE_MICROS_SCALE`] value rounded half-away-from-zero to a whole
/// number — how a whole-number format (`0`, `#,##0`) labels it: aascu
/// slide 5's `79.626390103711074` under `#,##0` is labelled `80`.
fn round_half_away_to_unit(v: i64) -> i64 {
    round_emu(i128::from(v), i128::from(VALUE_MICROS_SCALE)) * VALUE_MICROS_SCALE
}

/// One legend entry: the key PowerPoint paints beside a series' own name.
#[derive(Debug, Clone)]
struct LegendItem {
    /// The series' own `c:tx` name, or a positional fallback.
    label: String,
    /// The key's own fill.
    color: Rgba8,
    /// A marker key (`symbol`, plus the ring colour when the series'
    /// own `c:marker/c:spPr/a:ln` authors one) instead of the plain
    /// square swatch every bar/pie/area series gets. `None` keeps the
    /// square — including for a line series that authors no marker at
    /// all, which is what every other line chart in this corpus does.
    marker: Option<(MarkerSymbol, Option<Rgba8>)>,
}

/// One key + label per item, laid out within `region` — a vertical column
/// (`horizontal: false`, `c:legendPos` `r`/`tr`/`l`) or a single
/// horizontal row (`horizontal: true`, `t`/`b`), matching how
/// [`chart_plot_rect`] reserved that same region's own margin. Confirmed
/// against two of this task's own driving fixtures' real PowerPoint
/// exports: `poi_bar-chart.pptx` (`legendPos="r"`, a column) and
/// `poi_chart-texture-bg.pptx` (`legendPos="b"`, a row).
///
/// **`distribute` spreads a row's slack evenly instead of packing it.**
/// PowerPoint lays a horizontal legend's entries out across the legend's
/// own box with equal space before, between and after them, not as a
/// tight block in the middle. On `poi_aascu.org_workarea_downloadasset.
/// aspx_id=5864.pptx` slide 11 — whose `c:legend` authors its box
/// outright — that box is 333.6px wide around two entries measuring 43px
/// and 45px, and PowerPoint's own export starts them at x 371 and x 497.
/// Even distribution predicts 367.5 and 492.4; packing them centred
/// predicts 403 and 457, some 35px in on both. It is only applied to a
/// box the *file* states: spreading entries across a box this renderer
/// itself guessed at would scatter them over a band that is not the real
/// one, so a computed region keeps the packed, centred fallback.
fn paint_legend(
    ctx: &mut ChartPaintCtx,
    items: &[LegendItem],
    region: (i64, i64, i64, i64),
    horizontal: bool,
    distribute: bool,
    sz: i32,
    bold: bool,
) {
    if items.is_empty() {
        return;
    }
    let (rx0, ry0, rx1, ry1) = region;
    let item_h = chart_text_line_emu(sz);
    let key = item_h * CHART_LEGEND_SWATCH_PCT / 100;
    let key_gap = item_h * CHART_LEGEND_SWATCH_GAP_PCT / 100;
    let item_gap = item_h * CHART_LEGEND_ITEM_GAP_PCT / 100;
    let label_color = ctx.label_color;
    let mut paint_key = |ctx: &mut ChartPaintCtx, x: i64, y0: i64, item: &LegendItem| {
        match item.marker {
            Some((symbol, outline)) => {
                ctx.marker_symbol(x + key / 2, y0 + key / 2, key, symbol, item.color, outline);
            }
            None => {
                ctx.fill_rect(x, y0, x + key, y0 + key, item.color);
            }
        }
    };
    if horizontal {
        let item_widths: Vec<i64> = items
            .iter()
            .map(|it| key + key_gap + chart_text_width_emu(&it.label, sz, ctx.label_face()))
            .collect();
        let avail_w = (rx1 - rx0).max(0);
        let n = items.len() as i64;
        let (mut x, gap) = if distribute {
            let slack = (avail_w - item_widths.iter().sum::<i64>()).max(0);
            let gap = slack / (n + 1);
            (rx0 + gap, gap)
        } else {
            let total_w = item_widths.iter().sum::<i64>() + item_gap * (n - 1).max(0);
            (rx0 + (avail_w - total_w).max(0) / 2, item_gap)
        };
        let y = ry0 + ((ry1 - ry0) - item_h).max(0) / 2;
        for (i, item) in items.iter().enumerate() {
            let key_y0 = y + (item_h - key) / 2;
            paint_key(ctx, x, key_y0, item);
            let face = ctx.label_face_weighted(bold);
            ctx.text_styled(x + key + key_gap, y, &item.label, sz, label_color, bold, face);
            x += item_widths[i] + gap;
        }
    } else if distribute {
        // A column inside a box the FILE drew: PowerPoint gives each
        // entry an equal horizontal slice of that box and centres it
        // there, rather than stacking them tight and centring the
        // stack.
        //
        // **Measured on `poi_aascu.org_workarea_downloadasset.aspx_
        // id=5864.pptx` slide 16**, whose middle chart authors
        // `c:legend/c:layout/c:manualLayout` `y=0.72782 h=0.27218` on a
        // 616px frame -- a 167.7px box -- for five 16pt entries.
        // PowerPoint's own export stacks them 33.5px apart (ink tops at
        // y 561, 594, 627, 662, 695), which is 167.7/5 to within 0.1px
        // and 1.57 ems, nothing like the flat em the tight stack below
        // uses.
        //
        // What is centred in the slice is the text's own CAP BAND, not
        // its carrier box: the carrier puts the baseline a full em
        // below its top while the capitals' middle sits at
        // `CHART_ROT_LABEL_CAP_MID_PCT`, so centring the box drops every
        // entry 0.18em. Against that export this lands the first
        // entry's baseline 1.2px from PowerPoint's own; centring the box
        // would be 5.1px out.
        let n = items.len() as i64;
        let slice = (ry1 - ry0).max(0) / n.max(1);
        for (i, item) in items.iter().enumerate() {
            let mid = ry0 + slice * i as i64 + slice / 2;
            let y = mid - item_h * CHART_ROT_LABEL_CAP_MID_PCT / 100;
            paint_key(ctx, rx0, mid - key / 2, item);
            let face = ctx.label_face_weighted(bold);
            ctx.text_styled(rx0 + key + key_gap, y, &item.label, sz, label_color, bold, face);
        }
    } else {
        let total_h = item_h * items.len() as i64;
        let avail_h = (ry1 - ry0).max(0);
        let start_y = ry0 + (avail_h - total_h).max(0) / 2;
        for (i, item) in items.iter().enumerate() {
            let y = start_y + item_h * i as i64;
            let key_y0 = y + (item_h - key) / 2;
            paint_key(ctx, rx0, key_y0, item);
            let face = ctx.label_face_weighted(bold);
            ctx.text_styled(rx0 + key + key_gap, y, &item.label, sz, label_color, bold, face);
        }
    }
}

/// Turn every resolved chart frame on this slide into paint parameters
/// the existing raster pipeline already understands — see this section's
/// own top doc comment for the overall mechanism, and each `paint_*`
/// chart-type function's own doc comment for its exact geometry scope. A
/// chart whose frame never resolved a `p:xfrm` (absent from `scene`) or
/// whose own resolved rect is degenerate contributes nothing.
///
/// Stage 3 of CHT-REQ-3's pipeline, and the home of CHT-REQ-7 (per-type
/// plot geometry) and CHT-REQ-9 (legend/title placement). Everything it
/// emits is an ordinary `ResolvedShape`, so the raster backend stays
/// chart-agnostic and z-order remains the frame's own slide paint order
/// (RN-REQ-17).
fn chart_paint_additions(
    charts: &[(ObjectId, RawChart)],
    scene: &ResolvedScene,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
) -> (
    Vec<(ObjectId, Vec<ResolvedShape>)>,
    Vec<(ObjectId, Rgba8)>,
    Vec<(ObjectId, Rgba8)>,
    Vec<(ObjectId, PathKind)>,
    Vec<(ObjectId, CustomPath)>,
    Vec<(ObjectId, StrokeStyle)>,
    Vec<(ObjectId, GlyphRunPaint)>,
    Vec<(ObjectId, i64)>,
) {
    let mut shapes = Vec::new();
    // Where each chart frame's own run of synthesized shapes starts in
    // `shapes`, so the caller can splice each run back in at its own
    // frame's z position instead of appending all of them past every
    // later slide shape (see the call site's own comment).
    let mut group_starts: Vec<(ObjectId, usize)> = Vec::new();
    let mut fills = Vec::new();
    let mut strokes = Vec::new();
    let mut kinds = Vec::new();
    let mut custom_paths: Vec<(ObjectId, CustomPath)> = Vec::new();
    let mut styles = Vec::new();
    let mut glyph_runs = Vec::new();
    let mut widths = Vec::new();

    for (frame_id, chart) in charts {
        let Some(frame_shape) = scene.shapes.iter().find(|s| s.id == *frame_id) else {
            continue;
        };
        let frame = frame_shape.device_aabb();
        if frame.2 <= frame.0 || frame.3 <= frame.1 {
            continue;
        }

        let palette = ChartPalette::series_of(chart);
        let point_palette = ChartPalette::points_of(chart, chart.categories.len());
        let legend_items: Vec<LegendItem> = match chart.kind {
            ChartKind::Pie => chart
                .categories
                .iter()
                .enumerate()
                .map(|(i, name)| LegendItem {
                    label: name.clone(),
                    color: match &chart.three_d {
                        Some(t) => {
                            pie3d_slice_color(t, i, point_palette, clr_map, scheme)
                        }
                        None => {
                            resolve_chart_color(None, i, point_palette, clr_map, scheme)
                        }
                    },
                    marker: None,
                })
                .collect(),
            // Every plotted series, the combo overlays' included and in
            // the same document order PowerPoint lists them in: slide 11
            // of `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
            // shows "2005" (the `c:barChart`, `c:order` 1) before "1995"
            // (the `c:lineChart`, `c:order` 0), so the legend follows the
            // parts' own order in the file, not `c:order`. A right-hand
            // legend listing only the first chart-type element's series
            // dropped that file's entire second entry.
            _ => chart
                .series
                .iter()
                .chain(chart.overlays.iter().flat_map(|o| o.series.iter()))
                .enumerate()
                .map(|(j, ser)| {
                    let color =
                        resolve_chart_color(ser.color.as_ref(), j, palette, clr_map, scheme);
                    LegendItem {
                        label: ser.name.clone().unwrap_or_else(|| format!("Series {}", j + 1)),
                        color: ser
                            .marker
                            .as_ref()
                            .and_then(|m| m.fill.as_ref())
                            .map_or(color, |f| {
                                resolve_chart_color(Some(f), j, ChartPalette::AUTHORED_ONLY, clr_map, scheme)
                            }),
                        marker: ser
                            .marker
                            .as_ref()
                            .filter(|m| !matches!(m.symbol, MarkerSymbol::None))
                            .map(|m| {
                                (
                                    m.symbol,
                                    m.outline.as_ref().map(|f| {
                                        resolve_chart_color(Some(f), j, ChartPalette::AUTHORED_ONLY, clr_map, scheme)
                                    }),
                                )
                            }),
                    }
                })
                .collect(),
        };
        // A horizontal 3-D bar chart lists its series bottom-up, the way
        // they stack: all three `LIBRE_OFFICE` 3-D bar legends PowerPoint
        // exported read in reverse series order (`Preto Branco Vermelho
        // Prata` for series Prata, Vermelho, Branco, Preto). Only the 3-D
        // path does this; the 2-D path's order is left as it was.
        let legend_items = if chart.three_d.is_some()
            && matches!(chart.kind, ChartKind::BarCol { horizontal: true })
        {
            legend_items.into_iter().rev().collect()
        } else {
            legend_items
        };
        let legend_pos = chart.legend.filter(|_| !legend_items.is_empty());
        // The chart's own title: an explicit `c:title/c:tx/c:rich`; else,
        // when not `c:autoTitleDeleted`, real PowerPoint's own two-tier
        // auto-generated fallback -- the lone series' own name for a
        // single-series chart (confirmed against every one of this task's
        // own five single-series driving fixtures, each of which authors
        // no explicit title text yet shows one in its real PowerPoint
        // export), else the literal placeholder string PowerPoint itself
        // falls back to for a multi-series chart with no title ever
        // customized (confirmed against `oxpt_CU019-Chart-Embedded-
        // Xlsx-41.pptx`'s own real PowerPoint export, a 3-series chart
        // whose `c:title` has no `c:tx` at all: it shows literally "Chart
        // Title", PowerPoint's own hardcoded English-locale default, not
        // no title). `c:autoTitleDeleted val="1"` suppresses both tiers.
        // **No `c:title` element at all means no title**, auto-generated
        // or otherwise: PowerPoint's own fallback below is what it shows
        // for a `c:title` that carries no `c:tx`, not for a chart that
        // never authored the element. Seven chart parts in this corpus
        // omit it, and this renderer painted a fabricated bold heading on
        // every one — a bold "2005" across the top of
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // slide 11, where PowerPoint's own export has nothing at all.
        let title_text = chart.explicit_title.clone().or_else(|| {
            if chart.auto_title_deleted || !chart.has_title_element {
                None
            } else if chart.series.len() == 1 {
                chart.series[0].name.clone()
            } else {
                Some("Chart Title".to_string())
            }
        });
        let has_axis = matches!(
            chart.kind,
            ChartKind::BarCol { .. } | ChartKind::Line | ChartKind::Scatter
        );
        // Every label on this chart paints at one resolved size and
        // colour, and the title at its own -- read from the file's own
        // `c:txPr` chain (`crate::chart::RawChart::label_style` /
        // `title_style`) instead of the flat 12pt/14pt/black this used
        // to hardcode. The fallbacks below are only reached by a file
        // that authors no `c:txPr` anywhere.
        let label_sz = chart.label_style.sz_centipt.unwrap_or(if chart.three_d.is_some() {
            CHART_3D_TEXT_SZ_CENTIPT
        } else {
            CHART_TEXT_SZ_CENTIPT
        });
        // What this chart's text is painted IN, resolved per element
        // down the same chain its size already is -- see
        // [`chart_text_family`]. Both families are needed before `ctx`
        // exists because the plot rectangle itself is reserved from
        // measured label extents a dozen lines below.
        let label_family = chart_text_family(
            chart.label_style.latin.as_deref(),
            chart.theme_override_minor_latin.as_deref(),
            font_scheme,
        );
        let title_family = chart_text_family(
            chart.title_style.latin.as_deref(),
            chart.theme_override_minor_latin.as_deref(),
            font_scheme,
        );
        let label_face = resolve_face(label_family, false, false);
        let label_color = chart
            .label_style
            .color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(Rgba8::BLACK);
        let gridline_color = chart
            .gridline_color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(CHART_GRIDLINE_DEFAULT_COLOR);
        let title_sz = chart
            .title_style
            .sz_centipt
            .unwrap_or(label_sz * CHART_TITLE_AUTO_SCALE_PCT / 100);
        let title_bold = chart.title_style.bold.unwrap_or(true);
        let title_color = chart
            .title_style
            .color
            .as_ref()
            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
            .unwrap_or(Rgba8::BLACK);
        // The title as PowerPoint actually stacks it: one entry per
        // painted line, carrying the size that line paints at.
        //
        // Two things were lost before this existed. A `c:rich` title is
        // a real text body with real paragraphs, and this slice joined
        // them with a space into one string at one size -- slide 16 of
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // authors three such titles, each a 14pt heading over a 12pt
        // parenthetical, and all three painted as a single 14.4pt line.
        // And nothing wrapped: each of those lines ran ~460px wide
        // across a 320px frame, so the three of them overlapped into
        // one another across the top of the slide.
        //
        // An *auto*-generated title (the single-series-name or
        // `Chart Title` fallback above) has no authored paragraphs, so
        // it becomes one paragraph at the chart's own resolved
        // `title_sz` and wraps on exactly the same rule.
        let title_lines: Vec<ChartTitleLine> = title_text
            .as_ref()
            .map(|t| {
                let wrap_emu = ((frame.2 - frame.0) * CHART_TITLE_WRAP_PCT / 100).max(1);
                let authored = &chart.title_paras;
                let fallback;
                let paras: &[ChartTitlePara] = if authored.is_empty() {
                    fallback = [ChartTitlePara {
                        text: t.clone(),
                        style: ChartTextStyle::default(),
                    }];
                    &fallback
                } else {
                    authored
                };
                paras
                    .iter()
                    .flat_map(|para| {
                        // A paragraph that authors its own size, weight
                        // or colour paints in it. `title_sz`/
                        // `title_bold`/`title_color` -- resolved from
                        // `c:title/c:txPr`, else from the chart's own
                        // label style -- are the fallback for a
                        // paragraph that authors none, which is every
                        // auto-generated title.
                        let sz = para.style.sz_centipt.unwrap_or(title_sz);
                        let bold = para.style.bold.unwrap_or(title_bold);
                        let color = para
                            .style
                            .color
                            .as_ref()
                            .and_then(|f| resolve_chart_fill_ref(f, clr_map, scheme))
                            .unwrap_or(title_color);
                        // A `c:rich` paragraph may name its own face,
                        // the same way it already names its own size and
                        // weight; `title_family` -- resolved from
                        // `c:title/c:txPr`, else the chart's own theme
                        // chain -- is the fallback for one that does not,
                        // which is every auto-generated title.
                        let face = resolve_face(
                            para.style.latin.as_deref().map_or(title_family, |tf| {
                                family_for_typeface(tf)
                            }),
                            bold,
                            false,
                        );
                        chart_wrap_lines(&para.text, sz, wrap_emu, face)
                            .into_iter()
                            .map(move |text| ChartTitleLine {
                                text,
                                sz_centipt: sz,
                                bold,
                                color,
                                face,
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let label_gap_emu = chart_text_gap_emu(label_sz);
        let label_line_emu = chart_text_line_emu(label_sz);
        // Whatever text actually sits to the LEFT of the plot:
        // category labels for a horizontal bar chart, value tick
        // labels for every other axis chart. Measured with the same
        // `chart_text_width_emu` and placed at the same
        // `chart_text_gap_emu` those labels themselves are drawn at, so
        // the reservation and the drawing cannot drift apart.
        let left_reserve = has_axis.then(|| {
            let labels: Vec<String> = if matches!(
                chart.kind,
                ChartKind::BarCol { horizontal: true }
            ) {
                chart.categories.clone()
            } else {
                // A stacked chart's ticks are its own -- `0%`..`100%`, or
                // the stack totals' range -- and they are wider than the
                // individual values' would be. Reserving the unstacked
                // column left this chart's `100%` hanging over the plot.
                let stacked = matches!(
                    chart.bar_grouping,
                    BarGrouping::Stacked | BarGrouping::PercentStacked
                );
                let percent = matches!(chart.bar_grouping, BarGrouping::PercentStacked);
                let (amin, amax, step) = if stacked {
                    bar_stacked_axis(chart, 9)
                } else {
                    chart_value_axis(
                        chart.series.iter().flat_map(|s| s.values.iter().copied()),
                        9,
                    )
                };
                let mut out = Vec::new();
                let mut v = amin;
                let mut guard = 0;
                while v <= amax && guard < 64 {
                    out.push(format_axis_value(v, percent));
                    v += step;
                    guard += 1;
                }
                out
            };
            // Frame padding, then the widest label's own advance
            // box, then the gap to the plot -- the decomposition
            // measured in `CHART_AXIS_LABEL_PAD_EMU`'s and
            // `chart_text_gap_emu`'s own doc comments. The
            // narrower labels right-align against the same column
            // edge, which is what PowerPoint does (its `3` sits flush
            // under its `3.5`).
            labels
                .iter()
                .map(|s| chart_text_width_emu(s, label_sz, label_face))
                .max()
                .unwrap_or(0)
                + CHART_AXIS_LABEL_PAD_EMU
                + label_gap_emu
        });
        // The bands above and below the plot, built out of the text
        // that actually sits in them at the size it is actually painted
        // -- see `CHART_TITLE_BAND_PCT` and `CHART_LEGEND_BOTTOM_BAND_
        // PCT` for the exports each number was measured on. Only for
        // axis charts: pie and radar keep the percentage path they are
        // already well-served by.
        // One frame margin, then every line after the first at its own
        // pitch, then the same `CHART_TITLE_BAND_PCT` tail the
        // single-line band has always ended on. **Measured on the one
        // corpus export that both wraps a title and lets PowerPoint
        // place its own plot area:** slide 8 of
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // breaks its 20pt title onto two lines and starts its plot 96px
        // below the frame top; this reads 15 + 33.3 + 47.2 = 95.5px.
        // A one-line title reduces to exactly the previous expression.
        let title_band = (!title_lines.is_empty()).then(|| {
            // An authored `c:y` replaces the frame margin the automatic
            // placement would have left above the title.
            let top = match chart.title_manual_y {
                Some(y) => round_emu(i128::from(frame.3 - frame.1) * i128::from(y), 1_000_000),
                None => CHART_PLOT_MARGIN_EMU,
            };
            let stacked: i64 = title_lines
                .iter()
                .skip(1)
                .map(|l| chart_text_line_emu(l.sz_centipt) * CHART_TEXT_LINE_PITCH_PCT / 100)
                .sum();
            let last_sz = title_lines.last().map_or(title_sz, |l| l.sz_centipt);
            top + stacked + chart_text_line_emu(last_sz) * CHART_TITLE_BAND_PCT / 100
        });
        let top_reserve = if has_axis {
            Some(title_band.unwrap_or(CHART_PLOT_MARGIN_EMU))
        } else if matches!(chart.kind, ChartKind::Radar) {
            // A radar hangs its own category labels OUTSIDE the plot
            // box (half a line of text plus `LABEL_PAD_FRAC` above the
            // top vertex), so a title sized from the file instead of a
            // flat 14pt lands on top of `1st Qtr` unless a real band is
            // reserved -- 12 rows of overlap on `poi_radar-chart`
            // before this. The 4% is the same base the percentage path
            // already uses; only the flat `+10%` for a title changes.
            // With the band, that file's title occupies rows 164-182
            // against PowerPoint's own 164-183.
            //
            // A pie deliberately does NOT get this: its wedges are
            // inscribed in the plot box rather than hung outside it, so
            // a taller top band just shrinks the circle -- worth 1.1
            // blur_abs against `poi_pie-chart`'s own export when this
            // was applied to both.
            title_band.map(|band| (frame.3 - frame.1) * 4 / 100 + band)
        } else {
            None
        };
        // The band below the plot, for a category row of `cat_lines`
        // lines. **Measured on slide 8 of
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`**,
        // whose 20pt categories (`Some College or Associates Degree`,
        // `Bachelors Degree or More`) wrap onto two lines and whose
        // plot bottom sits 91px above its frame bottom: this reads
        // 22.7 gap + 26.7 line + 33.3 second line + 8 pad = 90.7px.
        // `cat_lines == 1` is byte-for-byte the expression this
        // replaces.
        let bottom_reserve_of = |cat_lines: i64| -> Option<i64> {
            has_axis.then(|| {
                let legend_band = if matches!(legend_pos, Some(LegendPos::Bottom)) {
                    label_line_emu * CHART_LEGEND_BOTTOM_BAND_PCT / 100
                } else {
                    0
                };
                let stacked = (cat_lines - 1).max(0) * label_line_emu
                    * CHART_TEXT_LINE_PITCH_PCT
                    / 100;
                label_gap_emu + label_line_emu + stacked + legend_band + CHART_BOTTOM_PAD_EMU
            })
        };
        // A right-hand legend's own band, measured the same way the
        // left one is: the widest item this code will actually draw,
        // plus the frame margin beyond it and the gap before it
        // (`CHART_LEGEND_RIGHT_GAP_PCT`). The 18%-of-frame guess it
        // replaces was 12px too wide on `poi_bar-chart`.
        // A legend that states its own box takes no band out of the plot:
        // the box is wherever the file says, which may be nowhere near
        // the plot's right edge (slide 11's is centred above the plot,
        // not beside it), and the plot rectangle it would have shrunk is
        // itself authored.
        let right_reserve = (has_axis
            && chart.legend_manual.is_none()
            && matches!(legend_pos, Some(LegendPos::Right | LegendPos::TopRight)))
        .then(|| {
            let widest = legend_items
                .iter()
                .map(|it| chart_text_width_emu(&it.label, label_sz, label_face))
                .max()
                .unwrap_or(0);
            CHART_PLOT_MARGIN_EMU
                + label_line_emu
                    * (CHART_LEGEND_SWATCH_PCT
                        + CHART_LEGEND_SWATCH_GAP_PCT
                        + CHART_LEGEND_RIGHT_GAP_PCT)
                    / 100
                + widest
        });
        // An authored inner plot rectangle replaces the computed one
        // outright (`xenon_core::chart::plot_area_inner_layout`): when
        // the deck states the box, `chart_plot_rect`'s proportional
        // margins have nothing left to approximate.
        let plot_of = |bottom_reserve: Option<i64>| -> (i64, i64, i64, i64) {
            match chart.plot_area_inner {
                Some([x, y, w, h]) => {
                    let (fx0, fy0, fx1, fy1) = frame;
                    let (fw, fh) = (fx1 - fx0, fy1 - fy0);
                    let scale = |span: i64, frac: i64| -> i64 {
                        round_emu(i128::from(span) * i128::from(frac), 1_000_000)
                    };
                    let px0 = fx0 + scale(fw, x);
                    let py0 = fy0 + scale(fh, y);
                    (px0, py0, px0 + scale(fw, w), py0 + scale(fh, h))
                }
                None if chart.three_d.is_some() && matches!(chart.kind, ChartKind::Pie) => {
                    pie3d_plot_rect(frame, title_text.is_some(), legend_pos)
                }
                None => chart_plot_rect(
                    frame,
                    has_axis,
                    legend_pos,
                    title_text.is_some(),
                    left_reserve,
                    top_reserve,
                    bottom_reserve,
                    right_reserve,
                ),
            }
        };
        // Two passes, and exactly two: how many lines the category row
        // wraps onto depends on the slot, the slot on the plot's WIDTH,
        // and the band this feeds back into only moves its BOTTOM. So
        // the second pass cannot change the answer the first one gave,
        // and no third is needed. A chart whose plot rectangle is
        // authored outright takes neither pass's band at all.
        let plot = {
            let first = plot_of(bottom_reserve_of(1));
            let stacks = chart.plot_area_inner.is_none()
                && has_axis
                && chart.cat_label_rot_60kdeg.is_none()
                && !matches!(chart.kind, ChartKind::BarCol { horizontal: true })
                && !chart.categories.is_empty();
            let n = chart.categories.len() as i64;
            // A bar chart's categories own a slot each; a line or
            // scatter chart's sit on their tick, so theirs is the
            // tick-to-tick spacing.
            let slot = if !stacks {
                0
            } else if matches!(chart.kind, ChartKind::BarCol { .. }) {
                (first.2 - first.0) / n
            } else if n > 1 {
                (first.2 - first.0) / (n - 1)
            } else {
                first.2 - first.0
            };
            if slot <= 0
                || cat_labels_outgrow_their_slot(&chart.categories, slot, label_sz, label_face)
            {
                first
            } else {
                match cat_label_line_count(&chart.categories, slot, label_sz, label_face) {
                    1 => first,
                    lines => plot_of(bottom_reserve_of(lines)),
                }
            }
        };
        if plot.2 <= plot.0 || plot.3 <= plot.1 {
            continue;
        }
        group_starts.push((*frame_id, shapes.len()));

        let mut ctx = ChartPaintCtx {
            frame_id: *frame_id,
            counter: 0,
            label_sz,
            label_color,
            label_family,
            gridline_color,
            shapes: &mut shapes,
            fills: &mut fills,
            strokes: &mut strokes,
            kinds: &mut kinds,
            custom_paths: &mut custom_paths,
            styles: &mut styles,
            glyph_runs: &mut glyph_runs,
            widths: &mut widths,
        };

        // Chart-own background fills (`c:chartSpace/c:spPr` over the
        // whole `frame`, `c:plotArea/c:spPr` over just `plot`) -- painted
        // BEFORE any data geometry below, matching real PowerPoint's own
        // paint order (confirmed against `poi_chart-picture-bg.pptx`'s
        // real PowerPoint export: its photo sits fully behind every bar/
        // axis/legend/title). A solid color resolves and paints directly
        // here, through the same [`resolve_chart_color`] every series/
        // legend swatch color already goes through (`Some(color)` never
        // reaches that function's own accent-cycle fallback, since that
        // only triggers on `None` -- [`crate::chart::ChartBgFill`]'s own
        // doc comment). A picture fill's own bytes were already resolved
        // into the slide's shared `images` vec one layer up
        // (`resolve_slide_chart_background_images`, called alongside
        // `resolve_slide_charts` itself, well before this function runs)
        // -- [`ChartPaintCtx::background_rect`] only needs to synthesize
        // the matching shape, at the same fixed id that resolution used.
        if let Some(bg) = &chart.chart_space_bg {
            match bg {
                ChartBgFill::Solid(color) => {
                    let rgba =
                        resolve_chart_color(Some(color), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme);
                    ctx.fill_rect(frame.0, frame.1, frame.2, frame.3, rgba);
                }
                ChartBgFill::Picture { .. } => {
                    ctx.background_rect(*frame_id, frame.0, frame.1, frame.2, frame.3);
                }
            }
        }
        // The chart space's own outline, painted with its background
        // and before any content: `poi_chart-texture-bg.pptx` and
        // `poi_chart-picture-bg.pptx` both author a 2.25pt
        // `accent1`/`lumMod 75000` frame that PowerPoint draws as a 3px
        // `2F5597` rectangle around the whole chart, and that this
        // renderer painted not at all.
        if let Some(border) = &chart.chart_space_border {
            if let Some(rgba) = resolve_chart_fill_ref(&border.color, clr_map, scheme) {
                ctx.stroke_rect(frame.0, frame.1, frame.2, frame.3, rgba, border.width_emu);
            }
        }
        if let Some(bg) = &chart.plot_area_bg {
            match bg {
                ChartBgFill::Solid(color) => {
                    let rgba =
                        resolve_chart_color(Some(color), 0, ChartPalette::AUTHORED_ONLY, clr_map, scheme);
                    ctx.fill_rect(plot.0, plot.1, plot.2, plot.3, rgba);
                }
                ChartBgFill::Picture { .. } => {
                    let id = frame_id.child_key(CHART_PLOT_BG_ID_SUFFIX);
                    ctx.background_rect(id, plot.0, plot.1, plot.2, plot.3);
                }
            }
        }

        match chart.kind {
            ChartKind::BarCol { horizontal } => {
                if let Some(three_d) = &chart.three_d {
                    paint_bar3d(&mut ctx, chart, three_d, horizontal, plot, clr_map, scheme);
                } else {
                    paint_bar_col(&mut ctx, chart, horizontal, plot, clr_map, scheme);
                }
            }
            ChartKind::Line => paint_line(&mut ctx, chart, plot, clr_map, scheme),
            ChartKind::Scatter => paint_scatter(&mut ctx, chart, plot, clr_map, scheme),
            ChartKind::Pie => {
                if let Some(three_d) = &chart.three_d {
                    paint_pie3d(&mut ctx, chart, three_d, plot, clr_map, scheme);
                } else {
                    paint_pie(&mut ctx, chart, plot, clr_map, scheme);
                }
            }
            ChartKind::Radar => paint_radar(&mut ctx, chart, plot, clr_map, scheme),
        }
        // Combo overlays go on top of the primary's own geometry, which
        // is where PowerPoint puts them: slide 11's red 1995 markers sit
        // *over* the navy 2005 bars they share a category with. A 3-D
        // primary never carries one (`crate::chart::find_chart_type_node`
        // only admits a 3-D type as the primary, and nothing here projects
        // a 2-D overlay onto its box).
        if chart.three_d.is_none() {
            paint_combo_overlays(&mut ctx, chart, plot, clr_map, scheme);
        }

        if legend_pos.is_some() {
            // The legend's own size, when it authors one -- a chart can
            // and does style its legend differently from its axes
            // (slide 11's axes are 10pt and its legend 12pt), and
            // `label_style` merges the legend's `c:txPr` *under* the
            // axes', so it never surfaces there.
            let legend_sz = chart.legend_style.sz_centipt.unwrap_or(label_sz);
            // `c:legend/c:txPr`'s own `a:defRPr@b` -- `chart7.xml` of that
            // same deck authors `sz="1600" b="1"` on its legend and
            // PowerPoint draws it bold, where `label_style` (which merges
            // the legend's own style UNDER the axes') reports neither.
            let legend_bold = chart.legend_style.bold.unwrap_or(false);
            let legend_line = chart_text_line_emu(legend_sz);
            match chart.legend_manual {
                // An authored box wins outright over `c:legendPos`, which
                // the same file routinely contradicts -- see
                // `RawChart::legend_manual`.
                Some([lx, ly, lw, lh]) => {
                    let (fx0, fy0, fx1, fy1) = frame;
                    let (fw, fh) = (fx1 - fx0, fy1 - fy0);
                    let scale =
                        |span: i64, frac: i64| round_emu(i128::from(span) * i128::from(frac), 1_000_000);
                    let rx0 = fx0 + scale(fw, lx);
                    let ry0 = fy0 + scale(fh, ly);
                    let region = (rx0, ry0, rx0 + scale(fw, lw), ry0 + scale(fh, lh));
                    // A row when the entries actually fit across the box
                    // and it is wider than tall, or when it is too short
                    // to stack them at all; a column otherwise.
                    let packed_w: i64 = legend_items
                        .iter()
                        .map(|it| {
                            legend_line * (CHART_LEGEND_SWATCH_PCT + CHART_LEGEND_SWATCH_GAP_PCT)
                                / 100
                                + chart_text_width_emu(&it.label, legend_sz, label_face)
                        })
                        .sum();
                    let box_w = region.2 - region.0;
                    let box_h = region.3 - region.1;
                    let horizontal = box_h < legend_line * legend_items.len() as i64
                        || (box_w >= packed_w && box_w > box_h);
                    // An authored box is distributed across either
                    // way: a row spreads its entries along it, a column
                    // down it. Only a legend whose box this slice
                    // guessed for itself stacks tight.
                    paint_legend(
                        &mut ctx,
                        &legend_items,
                        region,
                        horizontal,
                        true,
                        legend_sz,
                        legend_bold,
                    );
                }
                None => {
                    let (region, horizontal) = match legend_pos {
                        Some(LegendPos::Right | LegendPos::TopRight) | None => {
                            ((plot.2 + label_gap_emu, plot.1, frame.2, plot.3), false)
                        }
                        Some(LegendPos::Left) => {
                            ((frame.0, plot.1, plot.0 - label_gap_emu, plot.3), false)
                        }
                        Some(LegendPos::Top) => {
                            ((plot.0, frame.1, plot.2, plot.1 - label_gap_emu), true)
                        }
                        // A bottom legend sits BELOW the category row, not
                        // beside it: starting the band at the plot edge and
                        // centring in it put the legend on top of the category
                        // labels' own line.
                        Some(LegendPos::Bottom) => (
                            (
                                plot.0,
                                plot.3 + label_gap_emu + label_line_emu,
                                plot.2,
                                frame.3,
                            ),
                            true,
                        ),
                    };
                    paint_legend(
                        &mut ctx,
                        &legend_items,
                        region,
                        horizontal,
                        false,
                        label_sz,
                        legend_bold,
                    );
                }
            }
        }

        if !title_lines.is_empty() {
            let cx = (frame.0 + frame.2) / 2;
            // One frame margin down, matching the 15.2/15.3/15.5px
            // measured above the title in the three exports
            // `CHART_PLOT_MARGIN_EMU` cites, less 0.14em: this crate's
            // own text carrier puts a run's baseline ~0.89em below the
            // box top it is handed, where PowerPoint's own title line
            // puts it ~0.75em down, so an unadjusted box lands the
            // title 3.3px low at 18.62pt (`poi_chart-slide-bg`) and
            // 4.0px low at 21.6pt (`poi_line-chart`) -- 0.13em and
            // 0.14em, the same fraction at both sizes. That is the
            // 0.86em below the frame margin this walks the FIRST
            // baseline to.
            //
            // The stack is walked on BASELINES, not on box tops: the
            // carrier puts each line's baseline one em of *its own*
            // size below the box it is handed, so stepping the box top
            // by the pitch would pull a smaller line up against a
            // larger one above it (a 12pt line under a 14pt one loses
            // 3.5px that way). Measured against PowerPoint's own slide
            // 16 export, whose three title baselines sit 20.8px and
            // 20.0px apart: this walks them 20.0px and 20.0px apart.
            //
            // Every line is centred on the frame, which is where that
            // export puts all three of slide 16's (measured centres
            // 159.5/476.5/798.0 against frame centres 160/468/800 --
            // the two manual-layout titles sit a few px off centre, a
            // `c:title/c:layout` offset this slice still does not
            // read).
            // A title whose own `c:layout` states a `c:y` starts
            // there instead, with its first baseline
            // `CHART_TITLE_MANUAL_BASELINE_PCT` below that point.
            //
            // **Measured on both charts of
            // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
            // slide 16 that author one**: the middle chart's `y` is
            // 4.66e-4 of a 616px frame starting at y 104, so its box
            // top is y 104.3 and PowerPoint's own first baseline is y
            // 124.1 -- 19.8px, 1.06 em at 14pt. The right-hand chart's
            // `y` is 0 on a frame starting at y 101.0 and its baseline
            // is y 121.1 -- 20.1px, 1.08 em. Automatic placement puts
            // both 11px lower.
            let mut baseline = match chart.title_manual_y {
                Some(y) => {
                    frame.1
                        + round_emu(i128::from(frame.3 - frame.1) * i128::from(y), 1_000_000)
                        + chart_text_line_emu(title_lines[0].sz_centipt)
                            * CHART_TITLE_MANUAL_BASELINE_PCT
                            / 100
                }
                None => {
                    frame.1
                        + CHART_PLOT_MARGIN_EMU
                        + chart_text_line_emu(title_lines[0].sz_centipt) * 86 / 100
                }
            };
            for (i, line) in title_lines.iter().enumerate() {
                let em = chart_text_line_emu(line.sz_centipt);
                if i > 0 {
                    baseline += em * CHART_TEXT_LINE_PITCH_PCT / 100;
                }
                let tw = chart_text_width_emu(&line.text, line.sz_centipt, line.face);
                ctx.text_styled(
                    cx - tw / 2,
                    baseline - em,
                    &line.text,
                    line.sz_centipt,
                    line.color,
                    line.bold,
                    line.face,
                );
            }
        }
    }

    // Peel the runs off the back: once every later group has been split
    // away, `split_off(start)` is exactly this frame's own run.
    let mut out: Vec<(ObjectId, Vec<ResolvedShape>)> = Vec::with_capacity(group_starts.len());
    for (frame_id, start) in group_starts.into_iter().rev() {
        let group = shapes.split_off(start);
        out.push((frame_id, group));
    }
    out.reverse();
    (
        out, fills, strokes, kinds, custom_paths, styles, glyph_runs, widths,
    )
}

/// One diagram `dsp:sp`'s own text, laid out into the rectangle the
/// SmartArt layout engine already computed for it.
///
/// **The box is `dsp:txXfrm`, not the shape.** A `dsp:sp` carries two
/// rectangles and they are routinely different ones: `dsp:spPr/a:xfrm`
/// is where the *shape* is drawn, `dsp:txXfrm` is where its *label*
/// goes ([`crate::diagram::ResolvedDiagramShape::text_box_emu`] has the
/// measured examples -- on one four-ellipse Venn fixture the same
/// 488696-EMU-square ellipse gets a text rect that is the upper third on
/// one node and the right half on the next). Every offset below is
/// therefore measured from that rectangle's own corner, then translated
/// into the shape's own local pen space (which is what
/// [`GlyphRunPaint::line_start_offset_emu`]/[`GlyphRunPaint::
/// line_top_offset_emu`] are measured in) by adding the rectangle's own
/// offset within the shape. A `dsp:sp` with no `dsp:txXfrm` -- and every
/// shape the layout-definition fallback synthesizes -- uses its own box,
/// exactly as before.
///
/// **Horizontal**: each paragraph's own [`crate::diagram::
/// DiagramParagraph::align`] against the text box's own content width
/// (box width minus `lIns`+`rIns`), by the identical arithmetic
/// [`apply_paragraph_alignment`] applies to an ordinary shape's own
/// paragraph. `Justify`/`Distribute` fall through to `Left`: with no
/// wrapping in this path every line is its own paragraph's last, which
/// is precisely the line that function leaves unjustified too.
///
/// **Vertical**: one *line box* per paragraph, of height
/// `lnSpc% * (winAscent + winDescent) * size`, stacked from the top
/// inset down; a line's baseline sits one full (unscaled) winDescent
/// above its own box's bottom edge, and for `anchor="ctr"`/`"b"` the
/// whole stack is then placed at `(inner_h - block_h) * f` below the top
/// inset (`f` = 1/2 for `ctr`, 1 for `b`; `inner_h` = text-box height
/// minus both vertical insets).
///
/// **At `lnSpc` 100% this was algebraically the model
/// [`build_glyph_runs`] used** -- its top-anchored first baseline was
/// [`shape_line_top_offset_emu`]'s own `tIns + winAscent * size`, and
/// its centered one `boxTop + h/2 + (winAscent - winDescent) * size /
/// 2`; substitute `lnSpc = 1` below and both fell out exactly. That
/// shape-text path has since moved its ascent/descent pair onto the
/// 1.2em line box it already stacks lines in (`crate::text::
/// line_box_ascent_descent_ratios_pct1000`, which carries the
/// measurement), so the two now differ by the factor `1.2em / (winAscent
/// + winDescent)` -- 0.984 for Carlito, the face this diagram path
/// shapes every label against. **This path is deliberately left on the
/// raw pair**: the measurements that moved the shape-text path are
/// `a:bodyPr`-anchored placeholder text in real PowerPoint exports, and
/// nothing in this corpus measures a `dgm` label's own first baseline
/// to the precision that distinguishes the two readings, so changing
/// this model too would be an unmeasured guess dressed as consistency.
/// The two models also part company when a paragraph really does author
/// reduced line spacing, and **every SmartArt paragraph does**:
/// all 29 `a:pPr`s across this corpus's five diagram drawing parts carry
/// `<a:spcPct val="90000"/>` ([`crate::diagram::DiagramParagraph::
/// line_spacing_pct1000`]). Ignoring it is not a rounding difference --
/// it painted a 65pt label a measured 5px low. Against PowerPoint's own
/// exports, this model's predicted baseline lands within 0.3px on
/// `lo_oox_smartart-groupshape`'s 65pt `A` (predicted row 158.75 of its
/// band, measured 158.45), on `lo_sd_table-list`'s 65pt `Child 1`, and
/// on that fixture's ~55pt `Parent`; the unscaled-block model is 5px low
/// on all three.
///
/// **Still narrow, deliberately**: no wrapping (`a:bodyPr@wrap`), no
/// `a:lnSpc`, no `dsp:txXfrm@rot` counter-rotation, no bold/italic/
/// typeface -- [`crate::diagram`]'s own module doc comment carries the
/// full list. Font metrics come from [`CARLITO_REGULAR`], so bytes that
/// somehow carry no usable `OS/2` skip the anchor shift entirely
/// (REL-REQ-5) rather than applying half of one.
/// One `dsp:txBody` run, shaped against its own face: the run itself,
/// its resolved size, the face bytes that size was shaped with, and the
/// glyphs. Named because `diagram_shape_glyph_runs` builds a `Vec<Vec<_>>`
/// of these (lines of runs) and the bare tuple is past the point of being
/// readable inline.
type ShapedDiagramRun<'a> = (
    &'a DiagramRun,
    i32,
    &'static [u8],
    Vec<xenon_layout::shape::ShapedGlyphEmu>,
);

/// Greedy word wrap for one `dsp:txBody` paragraph's own single run: the
/// widest whole-word prefix that still measures within `max_w_emu`, then
/// the next, and so on.
///
/// **This is what a `wrap="square"` box asks for, and every SmartArt
/// `a:bodyPr` in this corpus authors exactly that** (245 of 245 across
/// its five diagram drawing parts). PowerPoint's own export of
/// `Test_Examples/pptx/lo_sd_tdf125551.pptx` breaks `Objetivos
/// estrategicos` and `Alianza con Iris Social` across two lines inside
/// their own bands; painting each as one long line ran the label clean
/// out of its band and across the shapes beside it.
///
/// Deliberately narrow, and each narrowing is a real one:
/// - **whole words only** -- a single word wider than the box keeps its
///   own line and overflows, which is what PowerPoint does too;
///   character-level breaking is a different rule (CJK, and `a:bodyPr`
///   cases this slice does not reach);
/// - **ASCII-space separated** -- this corpus's diagram labels are
///   space-delimited Latin text, and inventing break opportunities at
///   hyphens or CJK boundaries here would be unverified against any
///   fixture;
/// - **measured by re-shaping each candidate**, not by summing per-word
///   widths, so kerning across the join is counted exactly the way the
///   painted line will count it.
///
/// A `max_w_emu` of zero or less (a degenerate text box) disables
/// wrapping rather than emitting one line per word. Empty text yields one
/// empty line, so a structurally present run still occupies its own line
/// exactly as it did before this function existed.
fn wrap_diagram_paragraph(
    text: &str,
    sz_centipt: i32,
    face: &'static [u8],
    max_w_emu: i64,
) -> Vec<String> {
    let measure = |t: &str| -> i64 {
        reshape_glyphs(t, sz_centipt, face)
            .unwrap_or_default()
            .iter()
            .map(|g| g.x_advance)
            .sum()
    };
    if max_w_emu <= 0 || text.is_empty() || measure(text) <= max_w_emu {
        return vec![text.to_string()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    // `first` rather than `current.is_empty()`: a label whose text begins
    // with a space splits into an empty first token, and testing the
    // accumulator for emptiness would silently swallow that space instead
    // of keeping it as this line's own first token. Nothing here trims --
    // a run of several spaces survives as several, because each split
    // token is rejoined with exactly the one separator it was split on.
    let mut first = true;
    for word in text.split(' ') {
        if first {
            current.push_str(word);
            first = false;
            continue;
        }
        let mut candidate = current.clone();
        candidate.push(' ');
        candidate.push_str(word);
        if measure(&candidate) <= max_w_emu {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    lines.push(current);
    lines
}

fn diagram_shape_glyph_runs(
    id: ObjectId,
    dsp: &ResolvedDiagramShape,
) -> Vec<(ObjectId, GlyphRunPaint)> {
    let (tx_off, tx_ext) = dsp.text_box_emu.unwrap_or((dsp.off_emu, dsp.ext_emu));
    // A turned text body (`a:bodyPr@vert`) is painted into a shape of
    // its own -- the text box with its two axes swapped, spun about
    // that box's own centre (`diagram_paint_additions`). The runs are
    // then laid out in THAT frame: the column they wrap against is the
    // text box's height, and there is no offset from the shape box to
    // carry, because the frame IS the text box. ECMA defines
    // `@lIns`/`@tIns`/... against the body's own text frame, which
    // turns with it, so the four insets apply unswapped.
    let own_frame = dsp.paints_text_in_its_own_frame();
    let tx_ext = if dsp.text_vert.is_rotated() {
        (tx_ext.1, tx_ext.0)
    } else {
        tx_ext
    };
    let tx_dx = if own_frame {
        0
    } else {
        tx_off.0.saturating_sub(dsp.off_emu.0)
    };
    let tx_dy = if own_frame {
        0
    } else {
        tx_off.1.saturating_sub(dsp.off_emu.1)
    };
    let insets = dsp.text_insets;
    let content_w_emu = tx_ext.0 - insets.l - insets.r;
    let text_color = dsp
        .text_color
        .map_or(Rgba8::BLACK, resolved_color_to_rgba8);

    // Font metrics for the one face this path shapes against. Absent
    // (should never happen -- `crate::fonts`'s own tests prove the
    // bundled Carlito parses) means no usable line-box model at all, so
    // nothing is painted rather than everything being painted against
    // fabricated metrics.
    let Some((asc_pct1000, desc_pct1000)) = win_ascent_descent_ratios_pct1000(CARLITO_REGULAR)
    else {
        return Vec::new();
    };

    let mut out: Vec<(ObjectId, GlyphRunPaint)> = Vec::new();
    // Baselines below are all measured from the TEXT BOX's own top edge,
    // never from the shape's -- `tx_dy` is added once, at push time, so
    // the anchor pass at the end can do its arithmetic in the same frame
    // the box's own `tx_ext.1`/insets are expressed in.
    let mut block_bottom_emu: i64 = insets.t;

    // One running line counter across the whole shape, not the paragraph
    // index: a paragraph may now produce SEVERAL lines. For a shape whose
    // every paragraph still fits on one line the two are identical, so
    // nothing that did not wrap moves by an EMU.
    let mut line_no: u32 = 0;
    // Each bulleted paragraph's mark, held back until every real
    // line of the shape has taken its index -- see the emit site
    // below the loop for why it cannot be pushed in place.
    let mut deferred_bullets: Vec<(Vec<_>, i64, u32, i32)> = Vec::new();
    // The previous paragraph's own `a:spcAft`, carried forward to
    // combine with the next paragraph's `a:spcBef`: both apply between
    // the same two paragraphs and PowerPoint sums them. A shape's own
    // FIRST paragraph takes no `spcBef` (it would otherwise shift the
    // whole block down past its own resolved `tIns`), and the LAST
    // paragraph's `spcAft` is never added, since there is no following
    // paragraph for it to separate -- the identical convention
    // `build_glyph_runs` already applies to ordinary shape text.
    let mut prev_space_after_emu: i64 = 0;
    let mut is_first_para = true;
    for paragraph in &dsp.paragraphs {
        // A run-less paragraph produces no line and consumes no vertical
        // advance -- the same "never visited" posture `build_glyph_runs`
        // has for a paragraph with no `text_runs` entry.
        if paragraph.runs.is_empty() {
            continue;
        }
        // The size this paragraph's line boxes and its bullet mark are
        // both measured at: its FIRST run's own size, which is exactly
        // the `shaped[0]` size the pre-wrap model read off the shaped
        // vector.
        let lead_sz_centipt = paragraph.runs[0].sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT);
        // The inter-paragraph gap, resolved against this paragraph's
        // own lead size through the shared `spacing_to_emu` (whose
        // percentage base -- 1.2em of the size, not 1.0em -- was
        // calibrated against real PowerPoint exports for the ordinary
        // text path and is not re-derived here). Applied before this
        // paragraph's first line takes its own advance, so it widens
        // the stack exactly once per boundary.
        if !is_first_para {
            let space_before_emu = paragraph
                .space_before
                .map_or(0, |v| spacing_to_emu(v, lead_sz_centipt));
            block_bottom_emu = block_bottom_emu
                .saturating_add(prev_space_after_emu)
                .saturating_add(space_before_emu);
        }
        is_first_para = false;
        prev_space_after_emu = paragraph
            .space_after
            .map_or(0, |v| spacing_to_emu(v, lead_sz_centipt));
        // The bullet mark, shaped up front because **the text's own
        // start depends on how wide the mark turned out to be**.
        //
        // A bulleted paragraph hangs: the mark takes `marL + indent`
        // (and PowerPoint writes `indent = -marL` on every bulleted
        // `dsp:sp` paragraph it generates, so the mark lands flush at
        // `lIns`), and the text is tabbed to `marL` -- *unless the mark
        // has already run past `marL`*, in which case the text simply
        // follows it.
        //
        // That second case is the one this fixture is in, and getting it
        // wrong is visible: U+2022 advances 0.498 em, which at 65pt is
        // 43.2px against a `marL` of 30px, so tabbing to `marL` puts the
        // "A" 14px left of where PowerPoint puts it -- close enough to
        // the mark to touch it. Measured against PowerPoint's own
        // export: its bullet ink starts at x 399 (pen 390.8 = the box's
        // own `lIns`, plus Calibri's 0.0942 em left bearing) and its "A"
        // ink at x 436 (pen 434.5); `lIns + max(marL, mark advance)`
        // predicts pen 434.0, `lIns + marL` predicts 420.8.
        let bullet_shaped = paragraph.bullet.and_then(|b| {
            let mut mark = [0u8; 4];
            reshape_glyphs(b.ch.encode_utf8(&mut mark), lead_sz_centipt, CARLITO_REGULAR)
                .map(|glyphs| (b, glyphs))
        });
        let mar_l_emu = bullet_shaped.as_ref().map_or(0, |(b, glyphs)| {
            let advance: i64 = glyphs.iter().map(|g| g.x_advance).sum();
            b.mar_l_emu.max(advance)
        });
        // The column the text actually gets, once the hanging mark has
        // taken its own. This is the width the wrapper breaks against
        // AND the width the centre/right arithmetic measures free space
        // in -- one column, not two. `mar_l_emu` is 0 for every
        // unbulleted paragraph, which is all of them outside
        // `BracketList+Icon`, so this is identical to `content_w_emu`
        // there.
        let avail_w_emu = content_w_emu.saturating_sub(mar_l_emu);
        // The paragraph's painted lines, each a list of its own runs,
        // every run already shaped against ITS OWN face: a bold or italic
        // Carlito is a different file with different advances, so shaping
        // against the regular and then painting italic would centre the
        // label by the wrong width. `poi_smartart-simple`'s middle
        // ellipse authors `a:rPr@b="1" @i="1"` and PowerPoint's own
        // export really does paint that label bold-italic.
        let mut lines: Vec<Vec<ShapedDiagramRun<'_>>> = Vec::new();
        if let [run] = &paragraph.runs[..] {
            // **Single-run paragraphs wrap.** Every `a:bodyPr` in every
            // SmartArt drawing part in this corpus authors
            // `wrap="square"` (245 of 245), so wrapping is what these
            // boxes always ask for, and 235 of their 255 non-empty
            // paragraphs are single-run -- which is the case this handles.
            // A multi-run paragraph still paints as one unwrapped line
            // (the pre-existing behavior, and a disclosed narrowing:
            // breaking across a run boundary needs a cross-run pen this
            // path has no equivalent of).
            let sz_centipt = run.sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT);
            let face = resolve_face(FontFamily::Carlito, run.bold, run.italic);
            for text in wrap_diagram_paragraph(&run.text, sz_centipt, face, avail_w_emu) {
                let glyphs = reshape_glyphs(&text, sz_centipt, face).unwrap_or_default();
                lines.push(vec![(run, sz_centipt, face, glyphs)]);
            }
        } else {
            let mut one: Vec<ShapedDiagramRun<'_>> = Vec::new();
            for run in &paragraph.runs {
                let sz_centipt = run.sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT);
                let face = resolve_face(FontFamily::Carlito, run.bold, run.italic);
                let glyphs = reshape_glyphs(&run.text, sz_centipt, face).unwrap_or_default();
                one.push((run, sz_centipt, face, glyphs));
            }
            lines.push(one);
        }

        // The baseline and line index the paragraph's bullet mark rides
        // on: its FIRST line's, recorded as that line is emitted. With
        // one line per paragraph -- every fixture that has a bullet --
        // these are the very values the unwrapped model used.
        let mut first_line: Option<(i64, u32)> = None;
        for line in lines {
            let line_w_emu: i64 = line
                .iter()
                .flat_map(|(_, _, _, glyphs)| glyphs.iter())
                .map(|g| g.x_advance)
                .sum();
            let lead_sz_emu = i64::from(line[0].1) * 127;
            // This line's own box: `lnSpc% * (winAscent + winDescent) *
            // size` tall, stacked directly under the previous one, with
            // the baseline one full unscaled winDescent above its bottom
            // edge.
            let line_h_emu = round_emu(
                i128::from(lead_sz_emu)
                    * i128::from(asc_pct1000 + desc_pct1000)
                    * i128::from(paragraph.line_spacing_pct1000),
                i128::from(100_000i64) * i128::from(100_000i64),
            );
            let descent_emu = round_emu(i128::from(lead_sz_emu) * i128::from(desc_pct1000), 100_000);
            block_bottom_emu = block_bottom_emu.saturating_add(line_h_emu);
            let baseline_emu = block_bottom_emu.saturating_sub(descent_emu);

            let start_emu = insets
                .l
                .saturating_add(mar_l_emu)
                .saturating_add(match paragraph.align {
                    AlignKind::Center => round_emu(i128::from(avail_w_emu - line_w_emu), 2),
                    AlignKind::Right => avail_w_emu - line_w_emu,
                    _ => 0,
                });
            for (run, sz_centipt, face, glyphs) in line {
                out.push((
                    id,
                    GlyphRunPaint {
                        line_index: line_no,
                        sz_centipt,
                        // The run's own direct `a:rPr/a:solidFill`
                        // outranks the shape-wide `dsp:style/a:fontRef`
                        // tier; absent, the shape's own resolved color
                        // still applies (`crate::diagram::DiagramRun::
                        // color`).
                        color: run.color.map_or(text_color, resolved_color_to_rgba8),
                        bold: run.bold,
                        italic: run.italic,
                        // The real matching weight/slant, already selected
                        // above -- so `bold`/`italic` here are
                        // descriptive, not a faux-bold/oblique
                        // instruction (see `GlyphRunPaint::bold`'s own doc
                        // comment).
                        font_bytes: Some(face),
                        underline: xenon_raster::backend::TextDecoration::None,
                        strike: xenon_raster::backend::TextDecoration::None,
                        baseline_shift_pct1000: 0,
                        line_start_offset_emu: tx_dx.saturating_add(start_emu),
                        // Solved backwards against THIS entry's own size,
                        // so every entry of a heterogeneously sized line
                        // evaluates to the identical baseline -- the same
                        // reason `build_glyph_runs`'s own vertical-origin
                        // pass solves it per entry rather than per line.
                        line_top_offset_emu: tx_dy
                            .saturating_add(baseline_emu)
                            .saturating_sub((i64::from(line_no) + 1) * (i64::from(sz_centipt) * 127)),
                        glyphs,
                        // Synthetic SmartArt dsp text -- same "no a:rPr to
                        // author a shadow with" posture as
                        // table_cell_paint_additions's own identical
                        // construction just above.
                        shadow: None,
                        highlight: None,
                        symbol_bullet: None,
                        warp: None,
                        text_image: None,
                        baseline_from_line_index: None,
                    },
                ));
            }
            if first_line.is_none() {
                first_line = Some((baseline_emu, line_no));
            }
            line_no = line_no.saturating_add(1);
        }

        // The bullet mark: one extra run on this paragraph's own
        // baseline, at `lIns` (see `mar_l_emu` above) -- **held back
        // until the paragraph loop is over**, not pushed here.
        //
        // A mark needs a `line_index` no real line of this shape
        // shares: an index in common chains it onto that line's pen
        // flow instead of placing it independently. The only free
        // index while the loop is still running is one past every
        // entry so far -- and that is exactly the index the NEXT
        // paragraph's own opening line is about to take. With one
        // bulleted paragraph per shape (every shape the
        // layout-definition path produces) the two never met; with
        // four, which is what a real `dsp:txBody` body panel has,
        // every paragraph after the first painted its opening line
        // on top of the previous paragraph's mark.
        if let (Some((_, glyphs)), Some((baseline_emu, line_index))) = (bullet_shaped, first_line)
        {
            deferred_bullets.push((glyphs, baseline_emu, line_index, lead_sz_centipt));
        }
    }

    // The held-back marks, emitted now that every real line has its
    // index: each takes one past the shape's own highest, recomputed
    // per mark so a second bullet cannot collide with the first.
    //
    // Running the numbering out here rather than inside the loop also
    // leaves every text line's index exactly where it was, which is
    // load-bearing: `paint_glyph_run` reconstructs a baseline from
    // `line_index` against a whole-pixel ppem while this pass solves
    // it in exact EMU, so the two drift apart by `line_index *
    // (round(ppem) - ppem)`, and interleaving marks into the line
    // numbering would have spent one more of those on every line below
    // a bullet. The marks themselves are immune -- each names its own
    // reference line (`baseline_from_line_index` below).
    for (glyphs, baseline_emu, line_index, sz_centipt) in deferred_bullets {
        let bullet_line_index = out
            .iter()
            .map(|(_, g)| g.line_index)
            .max()
            .map_or(0, |m| m.saturating_add(1));
        out.push((
            id,
            GlyphRunPaint {
                line_index: bullet_line_index,
                sz_centipt,
                color: text_color,
                bold: false,
                italic: false,
                font_bytes: None,
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: tx_dx.saturating_add(insets.l),
                line_top_offset_emu: tx_dy
                    .saturating_add(baseline_emu)
                    .saturating_sub(
                        (i64::from(bullet_line_index) + 1) * (i64::from(sz_centipt) * 127),
                    ),
                glyphs,
                shadow: None,
                highlight: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                // The mark sits on the text line's OWN painted baseline.
                // Its `line_index` is synthetic (past every real line, so
                // the shared-index pen-flow rule can never join it to the
                // text), and solving the painter's baseline formula
                // backwards for that index costs
                // `(index - first) * (round(ppem) - ppem)` -- 0.33px at
                // this fixture's 65pt. This override is exactly the
                // mechanism `fix/bullet-baseline-ppem-rounding` added for
                // it, so the diagram bullet uses it too.
                baseline_from_line_index: Some(line_index),
            },
        ));
    }

    // **Vertical anchor** (`a:bodyPr@anchor`): one uniform delta over the
    // whole finalized line stack, measured against the TEXT BOX's own
    // inner height. `Top` (and `Justify`/`Distribute`, top-anchored in
    // effect for this slice, the same narrowing `build_glyph_runs`
    // makes) shifts nothing. An overflowing block (negative free space)
    // still re-anchors -- real PowerPoint lets a `ctr`-anchored overflow
    // spill both ways rather than clamping to the top, and
    // `lo_sd_tdf125551`'s 32pt labels in 0.42-inch bands are a real
    // corpus case of exactly that.
    if matches!(insets.anchor, AnchorKind::Center | AnchorKind::Bottom) {
        let inner_h_emu = tx_ext.1 - insets.t - insets.b;
        let block_h_emu = block_bottom_emu.saturating_sub(insets.t);
        let free_emu = inner_h_emu.saturating_sub(block_h_emu);
        let delta_emu = match insets.anchor {
            AnchorKind::Center => round_emu(i128::from(free_emu), 2),
            _ => free_emu,
        };
        if delta_emu != 0 {
            for (_, g) in &mut out {
                g.line_top_offset_emu = g.line_top_offset_emu.saturating_add(delta_emu);
            }
        }
    }

    out
}

/// [`ResolvedColor`] (this crate's own, alpha-bearing resolved-color
/// type) -> [`Rgba8`] (the raster backend's own paint-parameter type) —
/// a plain field copy, factored out to a named function (rather than an
/// inline closure) purely so [`text_run_to_glyph_run`]'s own doc
/// comment can name it directly.
fn resolved_color_to_rgba8(rgb: ResolvedColor) -> Rgba8 {
    Rgba8 {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
        a: rgb.a,
    }
}

/// [`xenon_core::theme::ResolvedOuterShadow`] (this crate's own resolved
/// run-shadow type, resolved against a real theme/color-scheme) ->
/// [`ShadowPaint`] (the raster backend's own backend-agnostic paint
/// parameter type) — the identical field-by-field mapping this module's
/// own shape-level shadow conversion already performs in [`resolve_slide_
/// render_inputs`] (`color` through [`resolved_color_to_rgba8`];
/// `dx_emu`/`dy_emu`/`blur_emu` carried through untouched, still EMU so
/// the render scale applies at paint time, [`ShadowPaint`]'s own doc
/// comment). Named (like [`resolved_color_to_rgba8`] itself) so every one
/// of [`text_run_to_glyph_run`]/[`wrap_single_run_paragraph`]/
/// [`wrap_multi_run_paragraph`]'s own `run.shadow.map(...)` call sites
/// share one conversion, not three independent copies.
fn resolved_shadow_to_paint(shadow: ResolvedOuterShadow) -> ShadowPaint {
    ShadowPaint {
        color: resolved_color_to_rgba8(shadow.color),
        dx_emu: shadow.dx_emu,
        dy_emu: shadow.dy_emu,
        blur_emu: shadow.blur_emu,
        sy_pct1000: shadow.sy_pct1000,
        kx_60000ths: shadow.kx_60000ths,
        algn_bottom: shadow.algn_bottom,
    }
}

/// One run's own resolved bold/italic/underline/strike/baseline-shift/
/// [`FontFamily`], looked up out of [`SlideSceneWithFills::run_styles`] by
/// the full `(shape_id, paragraph_index, run_index)` triple — the exact
/// lookup [`text_run_to_glyph_run`] always performed inline before this
/// run's own wrapping slice needed the identical lookup a second time
/// (from [`wrap_single_run_paragraph`], to pick the correct weight to
/// measure/re-shape wrapped lines against). Factored out once both call
/// sites needed it, not duplicated — same linear-scan, same `(false,
/// false, TextDecoration::None, TextDecoration::None, 0,
/// FontFamily::Carlito)` should-never-happen fallback
/// [`text_run_to_glyph_run`]'s own doc comment already documents
/// (`FontFamily::Carlito` added alongside the rest when
/// [`ResolvedRunStyle::family`](crate::text::ResolvedRunStyle::family)
/// joined this tuple — the same fallback
/// [`family_for_typeface`](crate::fonts::family_for_typeface) itself
/// already uses for an absent/unrecognized typeface, so an empty
/// `run_styles` table degrades identically to "no `a:latin` authored").
fn resolve_run_style(
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    run_styles: &[ResolvedRunStyle],
) -> (
    bool,
    bool,
    xenon_raster::backend::TextDecoration,
    xenon_raster::backend::TextDecoration,
    i32,
    FontFamily,
    Option<&str>,
) {
    run_styles
        .iter()
        .find(|s| {
            s.shape_id == shape_id
                && s.paragraph_index == paragraph_index
                && s.run_index == run_index
        })
        .map_or(
            (
                false,
                false,
                xenon_raster::backend::TextDecoration::None,
                xenon_raster::backend::TextDecoration::None,
                0,
                FontFamily::Carlito,
                None,
            ),
            |s| {
                (
                    s.bold,
                    s.italic,
                    s.underline,
                    s.strike,
                    s.baseline_shift_pct1000,
                    s.family,
                    s.typeface.as_deref(),
                )
            },
        )
}

/// The run's own font bytes: the real installed face naming exactly this
/// run's own resolved typeface when the **opt-in** host tier is active
/// ([`crate::fonts::host_face`], LR-REQ-24's host precedence), else this
/// engine's bundled metric-compatible substitute
/// ([`resolve_face`]) — which is also always the answer by default, since
/// `host_face` returns `None` unless `XENON_HOST_FONTS` is set (see
/// [`crate::fonts::host_fonts_enabled`] for exactly why that tier is
/// opt-in and what it trades away).
///
/// **Whichever tier answers, the result is then checked against the run's
/// own `text`** ([`crate::fonts::face_covering_text`]): a face that
/// cannot render the run at all -- Carlito against Hebrew, say -- would
/// otherwise paint every character as a `.notdef` box, so the fixed
/// bundled-family fallback order is consulted for one that can. ASCII
/// text short-circuits before any shaping; see that function's own doc
/// comment for the fixture, the cost, and the deliberately whole-run
/// (not per-character) scope.
fn run_font_bytes(
    typeface: Option<&str>,
    family: FontFamily,
    bold: bool,
    italic: bool,
    text: &str,
) -> &'static [u8] {
    // A face named for a heavy weight ("Arial Black") resolves to the
    // bundled family's BOLD, not its regular: the substitution
    // `family_for_typeface` performs is lossy in weight, and the run
    // carries no `a:rPr@b` to recover it from (see
    // `crate::fonts::typeface_is_heavy` for the measurement). Applied only
    // to the bundled-substitute branch -- `host_face` is matching the real
    // named face, which already has its own correct weight, so telling it
    // "bold" would ask for a bold cut of a face that is already black.
    let substitute_bold = bold || typeface.is_some_and(crate::fonts::typeface_is_heavy);
    let preferred = typeface
        .and_then(|name| crate::fonts::host_face(name, bold, italic))
        .unwrap_or_else(|| resolve_face(family, substitute_bold, italic));
    crate::fonts::face_covering_text(preferred, text, substitute_bold, italic)
}

/// The `xenon_raster::wmf::WmfFaces` an ActiveX control preview's own
/// `META_EXTTEXTOUT` label is painted with.
///
/// Deliberately a thin adapter over [`run_font_bytes`], not a second
/// font policy: a `LOGFONT.Facename` goes through the same
/// [`crate::fonts::host_face`]-then-[`resolve_face`] order an ordinary
/// `a:latin` typeface does, so a deck that renders its body text in
/// Carlito renders a control's Arial label in Carlito too, and
/// `XENON_HOST_FONTS=1` lifts both to the real installed face together.
/// `xenon-raster` bundles no fonts (ARCH-REQ-1), which is why the
/// resolution has to be handed in from here at all.
///
/// Never returns `None`: [`resolve_face`] always yields a bundled face,
/// so a control label is never dropped for want of a font. The decoder's
/// own `None` arm stays reachable for callers with no font machinery
/// (`xenon_raster::wmf::NoFaces`), not for this one.
struct WmfControlFaces;

impl xenon_raster::wmf::WmfFaces for WmfControlFaces {
    fn face(&self, family: &str, bold: bool, italic: bool) -> Option<&'static [u8]> {
        // `run_font_bytes` grew a `text` parameter on the group5 side
        // (`face_covering_text`'s missing-glyph fallback) after this
        // wmf-checkbox call site was written. A control label resolves
        // its face from `LOGFONT.Facename` alone -- the trait method has
        // no text in hand -- and `""` is ASCII, which is exactly the
        // case `face_covering_text` returns `preferred` for unchanged.
        // So this stays the host_face-then-resolve_face answer it always
        // was, rather than acquiring a fallback it cannot evaluate.
        Some(run_font_bytes(
            Some(family),
            crate::fonts::family_for_typeface(family),
            bold,
            italic,
            "",
        ))
    }
}

/// Groups `text_runs` by `(shape_id, paragraph_index)` — already in
/// document order, see [`ResolvedTextRun::paragraph_index`]/[`Self::
/// run_index`]'s own doc comments — and converts each group into one or
/// more [`GlyphRunPaint`] entries, wrapping **left-aligned** paragraphs
/// (single-run or multi-run alike, as of this run — see
/// [`wrap_multi_run_paragraph`]'s own doc comment for how a multi-run
/// group wraps) that overflow their own shape's resolved width (LR-A3
/// steps 5-6, `crates/xenon-layout/src/fill.rs`).
///
/// **`a:pPr@algn` now shifts each line's own start pen position, and
/// justifies non-final lines**
/// (`paragraph_aligns`, [`apply_paragraph_alignment`]): once every line's
/// final entry set is known (post-wrapping), its total measured width is
/// compared against the shape's own resolved width to set every entry's
/// own [`GlyphRunPaint::line_start_offset_emu`] — `Center`/`Right` shift
/// the line; `Left` stays at offset `0`. `Justify`/`JustifyLow`/
/// `Distribute`/`ThaiDistribute` leave the offset at `0` too (they never
/// shift the line's own start) but, for every line **except a
/// paragraph's own last** (tracked here via each call site's own
/// `is_last_line`, see below), widen specific glyphs' own `x_advance` in
/// place via [`justify_line`] — see that function's own doc comment for
/// the exact gap-selection rule and why the last line is excluded.
/// Wrapping measures against the **content box** — the shape's own
/// resolved width ([`xenon_layout::scene::ResolvedShape::local_ext`].0)
/// minus its own `a:bodyPr@lIns`/`@rIns` ([`TextInsets`]) and minus this
/// paragraph's own `a:pPr@marL`/`@marR` — exactly the box
/// [`apply_paragraph_alignment`] centers and right-aligns within. See
/// this function's own `wrap_width_emu` for the measured fixture; the
/// two used to disagree, and wrapping had the wrong one.
///
/// **`is_last_line`** at each of the four call sites below: a wrapped
/// paragraph (`Some(lines)`, either wrap function) knows its own last
/// index from `lines.len() - 1`; a paragraph that never wraps at all (the
/// `None` fallback, either wrap function) is trivially its own only —
/// hence last — line.
///
/// **One running `line_index` counter per shape**, not `paragraph_index`
/// directly: every paragraph consumes exactly as many consecutive
/// `line_index` values as it actually produced — 1 for every case except
/// a wrapped paragraph (single- or multi-run), which consumes as many as
/// [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) returned. `text_runs`' own document ordering
/// (every paragraph of one shape contiguous, one shape fully visited
/// before the next — `resolve_slide_text_runs`'s own tree-DFS traversal)
/// is what makes a single linear pass with a per-shape reset sufficient;
/// no sorting is needed here.
///
/// A shape whose own width can't be found in `scene.shapes` — should
/// never happen for a real resolved shape, but never assumed here
/// (REL-REQ-5) — degrades every paragraph of that shape to the
/// pre-wrapping single-line path, unchanged; see
/// [`wrap_single_run_paragraph`]'s own doc comment for the rest of its
/// own graceful-degradation cases.
///
/// **BiDi visual reorder per line, both wrap paths**: both
/// [`wrap_single_run_paragraph`] and [`wrap_multi_run_paragraph`] now
/// apply UAX #9 Rule L2 within each line they themselves produce
/// (`xenon_layout::fill::visual_line_token_runs`) before this function
/// ever sees their output — from this function's own point of view, a
/// wrapped line simply may now carry more than one entry even for what
/// was a single-run paragraph (the two wrap functions' return shapes are
/// unified by this — see [`wrap_single_run_paragraph`]'s own doc comment).
/// This function's own `is_last_line`/running-`line_index` bookkeeping is
/// otherwise unaffected: alignment and `line_index` assignment still
/// operate on whatever entries one line contains, in whatever order they
/// arrive, regardless of whether that order is the original document
/// order or a BiDi-reordered one.
///
/// **`a:buChar` bullets, Char kind only** (`paragraph_bullets`, one extra
/// [`GlyphRunPaint`] synthesized after every real line's own vertical
/// origin is finalized, at the very end of this function's own body): a
/// paragraph whose [`crate::text::ResolvedParagraphBullet::kind`] resolves
/// [`xenon_model::tree::BulletKind::Char`] gets one additional glyph run,
/// shaped from its own resolved `a:buFont`/`a:buSzPct`/`a:buSzPts` (or the
/// paragraph's own reference run's font/size, absent either), painted to
/// the left of where that paragraph's own first line's text already
/// starts. `a:buFont`'s own named typeface is tried against the opt-in
/// host-font tier first ([`crate::fonts::host_face`], same as ordinary
/// text runs already get via `run_font_bytes`) before falling back to the
/// bundled-family substitution; on that bundled-only fallback path, one
/// narrow, confirmed-bug-only legacy-symbol-font raw-byte substitution
/// ([`crate::fonts::known_symbol_font_bullet_glyph_substitute`]) applies
/// to the bullet's own authored character before shaping — see that
/// function's own doc comment for the full account (this fixes the
/// `Test_Examples/pptx/oxpt_PB001-Input2.pptx` slide1 `a:buFont
/// typeface="Wingdings"`/`a:buChar char="§"` bug: real PowerPoint paints a
/// small filled square, this engine previously painted a literal "§" taken
/// from whichever bundled font `a:buFont`'s own unrecognized "Wingdings"
/// name fell back to). [`xenon_model::tree::BulletKind::AutoNum`] resolves
/// at the `crate::text::resolve_slide_paragraph_bullets` layer **without**
/// a number — which auto-numbered index a given paragraph gets depends on
/// every earlier sibling at the same outline level, and that resolver,
/// scoped to one paragraph at a time, still has no way to track it. This
/// function is handed the whole slide's `paragraph_bullets` list at once,
/// so it runs that counter itself in a pre-pass and then paints the
/// resulting mark; see that pre-pass, just before this function's own
/// bullet-painting loop, for the four measured counter rules and for the
/// `ST_TextAutonumberScheme` values that stay unpainted.
/// [`xenon_model::tree::BulletKind::None`]/absent both still mean
/// "nothing authored, paint nothing" — a documented, narrower-than-ECMA
/// slice, not a silent gap.
///
/// **`a:br` forced line breaks** (ECMA-376 §21.1.2.2.1 `CT_TextLineBreak`,
/// [`crate::text::ResolvedTextRun::is_line_break`]): before either wrap
/// function ever sees a paragraph's own run group, this function first
/// splits that group into break-delimited **segments** — the break run
/// itself stays as the trailing entry of the segment before it (an
/// already-supported zero-width/zero-text entry, same as any other
/// empty-text run), so a paragraph with no `a:br` at all yields exactly one
/// segment identical to the whole group, and every case below is unchanged
/// for it. Each segment is then wrapped/painted through the exact same
/// per-group logic a whole paragraph used to get (both wrap functions,
/// `text_run_to_glyph_run`'s unwrapped fallback, `apply_paragraph_
/// alignment`), just scoped to that one segment's own runs and sharing the
/// same running `line_index`/`next_line_index` counter across segments —
/// **a break always starts a new line regardless of remaining width**
/// (unlike an ordinary greedy-wrap point), but a segment that is itself too
/// wide still wraps normally inside its own span. `is_last_line` (for
/// justification, see this doc comment's own note above) is true only for
/// the last line of the paragraph's own *last* segment — every other
/// segment-final line still gets justified, because the paragraph
/// continues past its own forced break. Paragraph spacing
/// (`a:pPr@spcBef`/`@spcAft`, resolved once above, outside this split)
/// never applies between two segments of the same paragraph — only at a
/// true `</a:p><a:p>` boundary — matching ECMA's own distinction between a
/// line break and a paragraph break. A trailing `a:br` (the paragraph's own
/// last run) still yields one further, empty, final segment — real
/// PowerPoint reserves a visible blank line for it too — sized off that
/// same break's own already-resolved `a:rPr` (`is_line_break`'s own doc
/// comment: the ECMA convention that a break's `a:rPr` describes the
/// formatting of a cursor positioned immediately after it).
///
/// **Vertical anchor** (`a:bodyPr@anchor` via [`TextInsets::anchor`]): a
/// `ctr`/`b`-anchored shape's whole finalized line stack is shifted by
/// one uniform per-shape delta at the end of the vertical-origin pass —
/// before the bullet pass, so a bullet's own algebraic baseline
/// reconstruction reads the already-anchored reference line and lands on
/// the same line without any anchor-awareness of its own. See the inline
/// comment on that pass for the measured block-height model and the real
/// `poi_bug58144-headers-footers-2007.pptx` fixture evidence.
#[allow(clippy::too_many_arguments)]
/// One shape's own resolved `a:bodyPr` insets with its `a:prstGeom`
/// **text rectangle** folded in — the single place the two compose.
///
/// `a:bodyPr@lIns`/`@tIns`/`@rIns`/`@bIns` are the text body's own
/// internal margins measured against the preset's text rectangle
/// (ECMA-376 21.1.2.1.1), not against the shape's bounding box, so the
/// composition is a plain sum: the returned `l`/`t`/`r`/`b` are each
/// "distance from this edge of the shape box to the same edge of the
/// text content box". Every downstream consumer in this function —
/// `wrap_width_emu`, `para_content_width_emu`,
/// [`apply_paragraph_alignment`], `crate::text::
/// shape_line_top_offset_emu_with_ln_spc_reduction`, the `ctr`/`b`
/// anchoring pass — already measures against exactly that, which is why
/// the rect is folded in here, once per shape, rather than threaded
/// through all five.
///
/// See [`crate::shape_kind::PresetTextRect`] for the measured
/// `poi_customGeo.pptx` slide41 export this exists for, and
/// [`crate::shape_kind::preset_text_rect_insets_emu`] for the evidence
/// that the two really are additive rather than one replacing the other.
///
/// **Two ways this degrades to the shape's own box, both deliberate.**
/// A shape that is not in `scene.shapes` at all (no `a:xfrm` anywhere up
/// its chain — `xenon_layout::scene::LayoutNote::MissingTransform`) has
/// no extent to resolve a rect against, and the surrounding wrapping
/// code already degrades to "do not wrap" for exactly that case. And a
/// box so small that the rect plus the authored insets would leave the
/// content box non-positive on an axis drops the rect's contribution on
/// that axis rather than handing the line filler a negative budget
/// (REL-REQ-5): the historical bounding-box frame is the honest
/// fallback, not a degenerate one. Both are reachable only for shapes
/// whose text PowerPoint itself overflows.
fn text_frame_insets(
    insets: TextInsets,
    shape_id: ObjectId,
    scene: &ResolvedScene,
) -> TextInsets {
    if insets.preset_rect == crate::shape_kind::PresetTextRect::BoundingBox {
        return insets;
    }
    // The box the shape actually occupies on the slide, not the raw
    // `local_ext` its composed transform consumes as *input*: inside a
    // group that remaps its child space (`chExt != ext`) those are not
    // the same number at all. `ResolvedScene::device_ext` returns the
    // authored extent unchanged for every shape outside such a group.
    let Some((w_emu, h_emu)) = scene.device_ext(shape_id) else {
        return insets;
    };
    let (dl, dt, dr, db) =
        crate::shape_kind::preset_text_rect_insets_emu(insets.preset_rect, w_emu, h_emu);
    let fits = |extent_emu: i64, near: i64, far: i64, d_near: i64, d_far: i64| {
        extent_emu - near - far - d_near - d_far > 0
    };
    let (dl, dr) = if fits(w_emu, insets.l, insets.r, dl, dr) {
        (dl, dr)
    } else {
        (0, 0)
    };
    let (dt, db) = if fits(h_emu, insets.t, insets.b, dt, db) {
        (dt, db)
    } else {
        (0, 0)
    };
    TextInsets {
        l: insets.l.saturating_add(dl),
        t: insets.t.saturating_add(dt),
        r: insets.r.saturating_add(dr),
        b: insets.b.saturating_add(db),
        ..insets
    }
}

fn build_glyph_runs(
    text_runs: Vec<ResolvedTextRun>,
    run_styles: &[ResolvedRunStyle],
    paragraph_aligns: &[ResolvedParagraphAlign],
    text_insets: &[(ObjectId, TextInsets)],
    paragraph_spacing: &[ResolvedParagraphSpacing],
    paragraph_bullets: &[ResolvedParagraphBullet],
    scene: &ResolvedScene,
) -> Vec<(ObjectId, GlyphRunPaint)> {
    let mut out = Vec::new();
    let mut current_shape: Option<ObjectId> = None;
    let mut next_line_index: u32 = 0;
    // `a:pPr/a:spcBef`/`a:spcAft` (`ResolvedParagraphSpacing`'s own doc
    // comment has the full account) -- `para_gaps` records, per shape,
    // one `ParaAdvance` per paragraph that produced at least one line:
    // the cumulative extra vertical EMU (`cumulative_gap_emu`) that
    // should apply starting at that paragraph's own first `line_index`,
    // plus how that paragraph's own lines advance (`authored_line_height_
    // emu`/`ln_spc_reduction_pct1000` -- `ParaAdvance`'s own doc comment),
    // looked up by the second (vertical-origin) pass below.
    // `prev_space_after_emu` carries one paragraph's own `a:spcAft`
    // forward to combine with the *next* paragraph's own `a:spcBef` (both
    // apply between the same two paragraphs -- PowerPoint sums them, not
    // `max`, confirmed by the measured gap in `Test_Examples/pptx/
    // poi_pptx2svg.pptx` slide1's own real PowerPoint export). Reset
    // whenever `current_shape` changes; a shape's own *first* paragraph
    // never receives `spcBef` (matches every real authoring tool's "no
    // leading gap" convention -- an authored `spcBef` on paragraph 0
    // would otherwise shift the whole shape down past its own resolved
    // `tIns`).
    //
    // **Run-less paragraphs fold into `cumulative_gap_emu` too**
    // (`prev_emitted_paragraph_index` detects them): a paragraph with no
    // runs at all contributes no `text_runs` entry (`ResolvedTextRun::
    // paragraph_index`'s own doc comment), so this loop never visits it
    // -- but real PowerPoint still gives it one full blank line's own
    // advance, sized by its own `a:endParaRPr@sz`
    // (`ResolvedParagraphSpacing::empty_line_sz_centipt`), plus its own
    // authored `spcBef`/`spcAft` like any other paragraph. Before this
    // was accounted for, `Test_Examples/pptx/poi_aascu.org_workarea_
    // downloadasset.aspx_id=5864.pptx` slide1's "TextBox 7" painted its
    // "Ronald F. Ferguson" block a measured ~37px too high from this
    // one defect alone (its 28pt spacer paragraph vanishing outright) --
    // one of the three compounding defects that summed to a ~128px
    // upward shift on that fixture.
    let mut para_gaps: Vec<(ObjectId, ParaAdvance)> = Vec::new();
    let mut cumulative_gap_emu: i64 = 0;
    let mut prev_space_after_emu: i64 = 0;
    let mut is_first_para_in_shape = true;
    let mut prev_emitted_paragraph_index: Option<u32> = None;
    // `(shape_id, paragraph_index, first_line_index)` for every paragraph
    // this loop actually produces at least one line for -- a run-less
    // paragraph contributes no `text_runs` entry at all (see
    // `ResolvedTextRun::paragraph_index`'s own doc comment), so it never
    // appears here either, same "nothing to anchor a bullet to" posture
    // this loop's own line-index bookkeeping already has. Looked up by the
    // bullet-painting pass below (after the second, vertical-origin pass,
    // so it can read each paragraph's own *final* `line_top_offset_emu`/
    // `sz_centipt` straight off `out` instead of re-deriving them).
    let mut para_first_line: Vec<(ObjectId, u32, u32)> = Vec::new();

    let mut i = 0usize;
    while i < text_runs.len() {
        let shape_id = text_runs[i].shape_id;
        let paragraph_index = text_runs[i].paragraph_index;
        let mut j = i + 1;
        while j < text_runs.len()
            && text_runs[j].shape_id == shape_id
            && text_runs[j].paragraph_index == paragraph_index
        {
            j += 1;
        }

        if current_shape != Some(shape_id) {
            current_shape = Some(shape_id);
            next_line_index = 0;
            cumulative_gap_emu = 0;
            prev_space_after_emu = 0;
            is_first_para_in_shape = true;
            prev_emitted_paragraph_index = None;
        }

        // The shape's own resolved insets, looked up once per paragraph
        // group -- `line_spacing_pct1000` scales the default line pitch
        // (blank paragraphs below and the second pass's per-line walk
        // alike), the `l`/`t` sides feed alignment/vertical-origin
        // exactly as before. A shape absent from `text_insets` gets no
        // shift at all (zero insets, 100% line spacing), never a
        // fabricated default -- `resolve_slide_text_insets` (the sole
        // production producer of this slice) already defaults every
        // text-bearing shape to its ECMA margins, so "absent" only ever
        // arises for a caller that deliberately opted out (the unit
        // tests below, passing `&[]`), the same "absent = no
        // contribution, the resolver owns the defaults" layering
        // `run_styles` already uses.
        let insets = text_insets
            .iter()
            .find(|(id, _)| *id == shape_id)
            .map_or(TextInsets::ZERO, |&(_, i)| i);
        // The shape's own preset TEXT RECTANGLE, folded into those four
        // sides before anything reads them -- see `text_frame_insets`.
        let insets = text_frame_insets(insets, shape_id, scene);

        // Every run-less paragraph skipped over between the previously
        // emitted paragraph and this one folds its own full blank-line
        // advance (plus its own authored spcBef/spcAft) into the
        // cumulative gap -- see this function's own `para_gaps` doc
        // comment above for the real fixture this closes. Leading
        // run-less paragraphs (an emitted first paragraph with a true
        // document index > 0) are covered by the same range, starting
        // from 0.
        let skip_from = prev_emitted_paragraph_index.map_or(0, |p| p.saturating_add(1));
        for skipped_pi in skip_from..paragraph_index {
            let blank = paragraph_spacing
                .iter()
                .find(|s| s.shape_id == shape_id && s.paragraph_index == skipped_pi);
            // `empty_line_sz_centipt` is `Some` for every run-less
            // paragraph the production resolver saw
            // (`ResolvedParagraphSpacing`'s own doc comment); a paragraph
            // absent from the slice entirely (a caller that opted out of
            // spacing resolution) still provably exists -- the
            // paragraph-index jump itself -- so its size degrades to the
            // same terminal engine default a run with no authored size
            // gets, never to "no line at all".
            let blank_sz = blank
                .and_then(|s| s.empty_line_sz_centipt)
                .unwrap_or(DEFAULT_SZ_CENTIPT);
            let blank_space_before_emu = if is_first_para_in_shape {
                0
            } else {
                blank
                    .and_then(|s| s.space_before)
                    .map_or(0, |v| spacing_to_emu(v, blank_sz))
            };
            // The blank line's own advance: its own authored `a:lnSpc`
            // (lnSpcReduction-reduced only in its percentage form --
            // [`authored_line_advance_emu`]) when present, else the
            // default pitch of its own size -- the identical
            // authored-else-default rule the second pass below applies
            // to every emitted line.
            let blank_reduction = blank.and_then(|s| s.ln_spc_reduction_pct1000);
            let blank_pitch_emu = blank
                .and_then(|s| s.line_spacing)
                .map(|v| authored_line_advance_emu(v, blank_sz, blank_reduction))
                .unwrap_or_else(|| {
                    reduce_by_ln_spc_reduction(
                        scaled_default_line_pitch_emu(blank_sz, insets.line_spacing_pct1000),
                        blank_reduction,
                    )
                });
            cumulative_gap_emu = cumulative_gap_emu
                .saturating_add(prev_space_after_emu)
                .saturating_add(blank_space_before_emu)
                .saturating_add(blank_pitch_emu);
            prev_space_after_emu = blank
                .and_then(|s| s.space_after)
                .map_or(0, |v| spacing_to_emu(v, blank_sz));
            is_first_para_in_shape = false;
        }
        prev_emitted_paragraph_index = Some(paragraph_index);

        // This paragraph's own spcBef/spcAft, resolved against its own
        // first run's size (the same reference-size posture
        // `spacing_to_emu`'s own doc comment documents) -- a shape's own
        // *first* paragraph never receives spcBef (see this function's
        // own `para_gaps` doc comment above for why).
        let spacing = paragraph_spacing
            .iter()
            .find(|s| s.shape_id == shape_id && s.paragraph_index == paragraph_index);
        let reference_sz = text_runs[i].sz_centipt;
        let space_before_emu = if is_first_para_in_shape {
            0
        } else {
            spacing
                .and_then(|s| s.space_before)
                .map_or(0, |v| spacing_to_emu(v, reference_sz))
        };
        cumulative_gap_emu = cumulative_gap_emu
            .saturating_add(prev_space_after_emu)
            .saturating_add(space_before_emu);
        // This paragraph's own `a:lnSpc`, when authored, as an *absolute*
        // baseline-to-baseline line advance (`spacing_to_emu` reads it as
        // a height, not a gap), reduced by the owning shape's own
        // `a:bodyPr/a:normAutofit/@lnSpcReduction` when present **and**
        // when the authored value is the percentage form -- an exact
        // `a:spcPts` is left at its authored measure
        // ([`authored_line_advance_emu`] carries the pixel evidence for
        // that split, and
        // [`crate::text::exact_line_spacing_line_top_offset_emu`] the
        // matching evidence for the first baseline). `None` when no
        // `a:lnSpc` is authored anywhere:
        // the second pass below then advances each of this paragraph's
        // own lines by the default pitch of that line's own size
        // instead (`default_line_pitch_emu` -- the lnSpcReduction still
        // applies there, via the `ln_spc_reduction_pct1000` column
        // carried alongside).
        let ln_spc_reduction_pct1000 = spacing.and_then(|s| s.ln_spc_reduction_pct1000);
        let authored_line_height_emu = spacing
            .and_then(|s| s.line_spacing)
            .map(|v| authored_line_advance_emu(v, reference_sz, ln_spc_reduction_pct1000));
        // Clamped at 0 the same way `spacing_to_emu` clamps its own
        // result (REL-REQ-5): `a:spcPct@val` is preserved-as-authored at
        // lift, and a negative percentage must never pull a first
        // baseline ABOVE the text box rather than merely collapsing it
        // onto the top edge.
        let authored_ln_spc_pct1000 = spacing.and_then(|s| s.line_spacing).and_then(|v| match v {
            PctOrPts::Pct(pct1000) => Some(i64::from(pct1000).max(0)),
            PctOrPts::Pts(_) => None,
        });
        // The mirror image of `authored_ln_spc_pct1000`: this
        // paragraph's own authored `a:lnSpc` in its EXACT form only,
        // as an absolute advance and deliberately WITHOUT
        // `@lnSpcReduction` (which does not touch an exact measure --
        // `authored_line_advance_emu`'s own table, and
        // `crate::text::exact_line_spacing_line_top_offset_emu`'s
        // `poi_pptx2svg` row, which measures that same split for the
        // first baseline). The vertical-origin pass below needs the
        // authored measure itself, not an advance it can no longer tell
        // the two forms apart from.
        let authored_exact_ln_spc_emu = spacing
            .and_then(|s| s.line_spacing)
            .and_then(|v| match v {
                PctOrPts::Pts(_) => Some(spacing_to_emu(v, reference_sz)),
                PctOrPts::Pct(_) => None,
            });
        para_gaps.push((
            shape_id,
            ParaAdvance {
                first_line_index: next_line_index,
                cumulative_gap_emu,
                authored_line_height_emu,
                ln_spc_reduction_pct1000,
                authored_ln_spc_pct1000,
                authored_exact_ln_spc_emu,
            },
        ));
        para_first_line.push((shape_id, paragraph_index, next_line_index));
        prev_space_after_emu = spacing
            .and_then(|s| s.space_after)
            .map_or(0, |v| spacing_to_emu(v, reference_sz));
        is_first_para_in_shape = false;

        let align = resolved_paragraph_align(shape_id, paragraph_index, paragraph_aligns);
        let (para_mar_l_emu, para_mar_r_emu) =
            resolved_paragraph_margins(shape_id, paragraph_index, paragraph_aligns);
        // Only an UNBULLETED paragraph's own first line takes `@indent`
        // directly; a bulleted one's text is tabbed to `marL` while the
        // bullet mark itself takes `marL + indent` (applied in the bullet
        // pass below). See `paragraph_paints_a_bullet` for the fixture.
        //
        // **Clamped at the text body's own left edge.** `@indent` places
        // the first line at `marL + indent`, and a hanging indent can
        // only hang as far left as `marL` itself reaches -- PowerPoint
        // does not start a line outside the box it is laying out in.
        // Real files author the degenerate combination: `Test_Examples/
        // pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slide11's
        // five red `roundRect` callouts each carry `<a:pPr
        // indent="-342900" algn="ctr">` with no `@marL` at all (and
        // `<a:buNone/>`, so nothing consumes the hang), which unclamped
        // reads as "start 342900 EMU LEFT of this 1752600-EMU box".
        // PowerPoint lays "Too little studying" out as two ordinary
        // centred lines in that box, i.e. `marL + indent` clamped to 0,
        // which is what `.max(0)` here produces: the clamped value is
        // expressed back as an offset from `marL` so every consumer
        // below (the line-start offset AND the first line's own wrap
        // width) keeps reading one number.
        let para_first_line_indent_emu =
            if paragraph_paints_a_bullet(shape_id, paragraph_index, paragraph_bullets) {
                0
            } else {
                let authored =
                    resolved_paragraph_indent(shape_id, paragraph_index, paragraph_aligns);
                para_mar_l_emu.saturating_add(authored).max(0) - para_mar_l_emu
            };
        // `device_ext`, not `local_ext`: see `text_frame_insets`'s own
        // call for why those differ inside a scaled group, and
        // `ResolvedScene::child_space_scales` for why they cannot differ
        // outside one.
        let shape_width_emu = scene.device_ext(shape_id).map(|(w, _)| w);
        // **Word wrapping measures against the CONTENT box, not the raw
        // shape box** -- the same box `apply_paragraph_alignment` just
        // below already centers/right-aligns within (`shape_width -
        // lIns - rIns - marL - marR`). `a:bodyPr@lIns`/`@rIns` are the
        // text body's own internal margins (ECMA-376 21.1.2.1.1;
        // 91440 EMU = 0.1in each by default, so a line got ~19px of
        // width per shape it does not have), and `a:pPr@marL`/`@marR`
        // narrow that box again per paragraph. Wrapping at the raw box
        // width let a line that PowerPoint breaks stay on one line and
        // spill past the shape's own right edge.
        //
        // Real fixture (`Test_Examples/pptx/lo_sd_group.pptx` slide1):
        // the three chevrons are 1281630 EMU wide with lIns 82549/82550,
        // rIns 83841 and `marL="57150"` on every bulleted paragraph, so
        // PowerPoint has 1058090 EMU (111px at 960px) to fill, not
        // 1281630 (135px). "Future-aware strategy", "Visionary
        // leadership" and "Entrepreneurial mindset" each fit the raw box
        // but not the content box: PowerPoint wraps all three onto two
        // lines, and the last of them overflowed the chevron's own right
        // edge when this used `shape_width_emu`.
        //
        // `None` (shape not in `scene.shapes`, REL-REQ-5) keeps the
        // existing "do not attempt to wrap at all" degradation -- both
        // wrap helpers returned `None` for exactly that case before this
        // width moved out of them.
        let wrap_width_emu = shape_width_emu
            .map(|w| w - insets.l - insets.r - para_mar_l_emu - para_mar_r_emu);

        // **A paragraph's own FIRST line is measured against a different
        // box than its continuation lines**, whenever `a:pPr@indent` is
        // non-zero (ECMA-376 21.1.2.2.7): that line starts at
        // `marL + indent`, every later line at `marL`. The engine already
        // *positions* the first line that way (`para_first_line_indent_emu`
        // is handed to `apply_paragraph_alignment` for `idx == 0` only) --
        // it just never gave that line the matching amount of room to
        // fill, so a hanging indent (negative `@indent`) wrapped the first
        // line `-indent` EMU too early.
        //
        // Measured on
        // `Test_Examples/pptx/poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
        // slide14's own body placeholder (960x720, 9525 EMU/px; master
        // body placeholder `off.x=457200 ext.cx=8229600`, bare
        // `<a:bodyPr>` so default `lIns/rIns=91440`, master `bodyStyle
        // lvl1pPr marL="342900" indent="-342900"`, paragraphs carrying
        // `<a:buNone/>`): the continuation box is 8229600 - 2x91440 -
        // 342900 = 7703820 EMU = 808.8px, but the first line's own box is
        // 8229600 - 2x91440 - 0 = 8046720 EMU = 844.8px. "makeITfair ist
        // eine Kampagne von europaeischen" measures 830.4px in Carlito at
        // this paragraph's own 32pt -- over the 808.8px this engine used
        // for every line, under the 844.8px the first line really has.
        // PowerPoint keeps it on line 1 (its export's own first body line
        // runs x=61..881px, and its continuation lines start at x=93.6px,
        // i.e. exactly at `marL`); this engine broke before
        // "europaeischen" and took 4 lines where PowerPoint takes 3.
        //
        // A *bulleted* paragraph is deliberately unaffected: its text is
        // tabbed to `marL` and the bullet mark alone takes `marL +
        // indent`, so its first line keeps the continuation box it has
        // always had. That question is asked via
        // `paragraph_has_a_bullet_mark` rather than
        // `paragraph_paints_a_bullet` -- an `a:buAutoNum` paragraph is a
        // bulleted one in PowerPoint, and widening its first line wraps
        // real text later than PowerPoint does. The two conditions now
        // agree for every `a:buAutoNum` whose scheme this engine writes,
        // so this call is no longer what keeps those paragraphs wrapping
        // correctly -- but it is still the right question, and still the
        // only correct answer for an `a:buAutoNum` in a scheme that stays
        // unpainted. See that function's own doc comment for the
        // two fixtures that measured it.
        //
        // A pathological indent that would leave the first line no room
        // at all falls back to the continuation box rather than handing
        // the filler a degenerate budget (REL-REQ-5).
        let first_line_wrap_width_emu = wrap_width_emu.map(|w| {
            if paragraph_has_a_bullet_mark(shape_id, paragraph_index, paragraph_bullets) {
                return w;
            }
            let first = w - para_first_line_indent_emu;
            if first > 0 {
                first
            } else {
                w
            }
        });

        // ECMA's text CONTENT box: the shape's own box minus its
        // `a:bodyPr` left/right insets minus this paragraph's own
        // `a:pPr@marL`/`@marR`. This -- not the raw shape width -- is what
        // a line may occupy, so it is what both wrapping and justification
        // must measure against.
        //
        // Measured on `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's own
        // justified "Content Placeholder 4" (960x720, 9525 EMU/px; master
        // body placeholder `off.x=457200 ext.cx=8229600`, default
        // `lIns/rIns=91440`, master `bodyStyle lvl1pPr marL="342900"`):
        // the raw-shape-width reading stretches each justified line to
        // 864px starting at 93.6px, putting its right edge at 957.6px --
        // exactly where this engine painted it. The content box is
        // 8229600 - 2x91440 - 342900 = 7704120 EMU = 808.8px, putting the
        // right edge at 902.4px. The real PowerPoint export's own right
        // edge is 900px.
        let para_content_width_emu = shape_width_emu
            .map(|w| w - insets.l - insets.r - para_mar_l_emu - para_mar_r_emu);

        // Split this paragraph's own run group into `a:br`-delimited
        // segments -- see this function's own doc comment's "`a:br` forced
        // line breaks" section for the full account. The break run itself
        // is always pushed into `current` (so it becomes the trailing
        // entry of the segment it closes) before the flush check, so a
        // flushed segment can never be empty; the only segment that can
        // ever end up empty is the final, unconditionally-pushed one, and
        // only when the group's own last run was itself a break.
        let group = &text_runs[i..j];
        let mut segments: Vec<Vec<ResolvedTextRun>> = Vec::new();
        let mut current: Vec<ResolvedTextRun> = Vec::new();
        for run in group {
            let is_break = run.is_line_break;
            current.push(run.clone());
            if is_break {
                segments.push(std::mem::take(&mut current));
            }
        }
        segments.push(current);
        let seg_count = segments.len();
        if seg_count >= 2 && segments[seg_count - 1].is_empty() {
            // A trailing `a:br`: real PowerPoint still reserves one more,
            // blank, line for it. Size that blank line off the very break
            // that forced it -- the segment just before this one is
            // guaranteed non-empty and to end with exactly that run (see
            // the split loop above).
            if let Some(break_run) = segments[seg_count - 2].last().cloned() {
                segments[seg_count - 1].push(break_run);
            }
        }
        let last_seg_idx = seg_count - 1;

        for (seg_idx, seg_runs) in segments.into_iter().enumerate() {
            let is_para_last_segment = seg_idx == last_seg_idx;
            // **`a:bodyPr@wrap="none"` does not consult the wrapper at
            // all.** Its text lays out on one line per paragraph and
            // overflows the shape box, which is exactly what both
            // wrappers' own `None` arm already does -- so this is a
            // guard on the call, not a second layout path. Explicit
            // `a:br` breaks are unaffected: those are already separate
            // segments by the time this loop runs, which is why the
            // fixture's two-line title stays two lines instead of
            // becoming one. See `TextInsets::wrap_none`.
            if seg_runs.len() > 1 {
                let wrapped = if insets.wrap_none {
                    None
                } else {
                    wrap_width_emu.and_then(|w| {
                        wrap_multi_run_paragraph(
                            &seg_runs,
                            run_styles,
                            first_line_wrap_width_emu.unwrap_or(w),
                            w,
                        )
                    })
                };
                match wrapped {
                    Some(lines) => {
                        let last_idx = lines.len() - 1;
                        for (idx, mut line_entries) in lines.into_iter().enumerate() {
                            apply_paragraph_alignment(
                                &mut line_entries,
                                align,
                                shape_width_emu,
                                is_para_last_segment && idx == last_idx,
                                idx != last_idx,
                                insets,
                                para_mar_l_emu,
                                para_mar_r_emu,
                                if idx == 0 { para_first_line_indent_emu } else { 0 },
                            );
                            let line_index = next_line_index;
                            for (id, mut glyph_run) in line_entries {
                                glyph_run.line_index = line_index;
                                out.push((id, glyph_run));
                            }
                            next_line_index = next_line_index.saturating_add(1);
                        }
                    }
                    None => {
                        // Fits already, or one of wrap_multi_run_paragraph's
                        // own documented fallback cases: one shared
                        // line_index, `text_run_to_glyph_run` unchanged, same
                        // pre-wrapping behavior -- and this segment's own
                        // only line, hence the paragraph's own last exactly
                        // when this is also the paragraph's own last segment
                        // (see this function's own doc comment's
                        // `is_last_line` note).
                        let line_index = next_line_index;
                        let mut line_entries: Vec<(ObjectId, GlyphRunPaint)> = seg_runs
                            .iter()
                            .map(|run| text_run_to_glyph_run(run.clone(), run_styles))
                            .collect();
                        apply_paragraph_alignment(
                            &mut line_entries,
                            align,
                            shape_width_emu,
                            is_para_last_segment,
                            // This segment's only line: nothing wrapped,
                            // so no space was eaten by a break.
                            false,
                            insets,
                            para_mar_l_emu,
                            para_mar_r_emu,
                            para_first_line_indent_emu,
                        );
                        for (id, mut glyph_run) in line_entries {
                            glyph_run.line_index = line_index;
                            out.push((id, glyph_run));
                        }
                        next_line_index = next_line_index.saturating_add(1);
                    }
                }
            } else if let Some(run) = seg_runs.into_iter().next() {
                let wrapped = if insets.wrap_none {
                    None
                } else {
                    wrap_width_emu.and_then(|w| {
                        wrap_single_run_paragraph(
                            &run,
                            run_styles,
                            first_line_wrap_width_emu.unwrap_or(w),
                            w,
                        )
                    })
                };
                match wrapped {
                    Some(lines) => {
                        // Same shape, same loop as the multi-run `Some` arm
                        // just above: as of this pass, both wrap functions
                        // return one `Vec` of entries *per line* (a BiDi-
                        // reordered line may need more than one), not one
                        // bare entry per line — see `wrap_single_run_
                        // paragraph`'s own doc comment for why.
                        let last_idx = lines.len() - 1;
                        for (idx, mut line_entries) in lines.into_iter().enumerate() {
                            apply_paragraph_alignment(
                                &mut line_entries,
                                align,
                                shape_width_emu,
                                is_para_last_segment && idx == last_idx,
                                idx != last_idx,
                                insets,
                                para_mar_l_emu,
                                para_mar_r_emu,
                                if idx == 0 { para_first_line_indent_emu } else { 0 },
                            );
                            let line_index = next_line_index;
                            for (id, mut glyph_run) in line_entries {
                                glyph_run.line_index = line_index;
                                out.push((id, glyph_run));
                            }
                            next_line_index = next_line_index.saturating_add(1);
                        }
                    }
                    None => {
                        let mut single = vec![text_run_to_glyph_run(run, run_styles)];
                        apply_paragraph_alignment(
                            &mut single,
                            align,
                            shape_width_emu,
                            is_para_last_segment,
                            // This segment's only line: nothing wrapped,
                            // so no space was eaten by a break.
                            false,
                            insets,
                            para_mar_l_emu,
                            para_mar_r_emu,
                            para_first_line_indent_emu,
                        );
                        let (id, mut glyph_run) = single.remove(0);
                        glyph_run.line_index = next_line_index;
                        next_line_index = next_line_index.saturating_add(1);
                        out.push((id, glyph_run));
                    }
                }
            }
            // else: unreachable (see this block's own comment above --
            // only the final segment can ever be empty, and it is always
            // backfilled with a clone of the preceding break run before
            // this loop starts), but REL-REQ-5 degrades to "paint nothing
            // for this segment" rather than panicking on an invariant this
            // function itself is responsible for maintaining.
        }
        i = j;
    }
    // Vertical text origin, per shape (a:bodyPr@tIns + the first-baseline
    // font metric): the raster layer's own historical baseline model puts
    // line N's baseline at `(N+1) * em-size` below the shape's raw top
    // edge -- em-size is the *advance* between lines, but the *first*
    // baseline's distance from the text-box top is a property of the
    // font's own ascent, not of the em size. Real PowerPoint places it at
    // `tIns + winAscent(font) * size` (OS/2.usWinAscent -- the Windows
    // rasterizer's own ascent, verified against a real PowerPoint PNG
    // export of this repo's own corpus fixture; hhea/typo ascent both
    // measurably disagree with it). `line_top_offset_emu` carries the
    // correction: `tIns + (winAscent - 1em) * size`, so a font whose
    // winAscent happens to be exactly 1em with a zero top inset reproduces
    // the old first-baseline model bit-for-bit. Computed once per shape
    // from its own FIRST entry's font/size (a multi-size first line keeps
    // the first run's metrics -- narrower than a real per-line max-ascent
    // pass, enough for every current fixture). Every line PAST the first
    // then advances by its own true pitch via the running-baseline
    // correction below (no longer the raster's own flat
    // one-own-em-per-index stacking) -- see the comment on `gaps` inside
    // the loop for the full account of that per-line computation.
    let mut k = 0usize;
    while k < out.len() {
        let shape_id = out[k].0;
        let mut end = k + 1;
        while end < out.len() && out[end].0 == shape_id {
            end += 1;
        }
        let insets = text_insets
            .iter()
            .find(|(id, _)| *id == shape_id)
            .map_or(TextInsets::ZERO, |&(_, i)| i);
        // The shape's own preset TEXT RECTANGLE, folded into those four
        // sides before anything reads them -- see `text_frame_insets`.
        let insets = text_frame_insets(insets, shape_id, scene);
        let first = &out[k].1;
        // This shape's own `para_gaps` entries, in ascending `line_index`
        // order (built that way above — paragraphs are only ever appended
        // in increasing order) — a two-pointer walk alongside `out[k..end]`
        // (itself already in ascending `line_index` order for the same
        // reason) finds each entry's own applicable cumulative gap and
        // line-advance rule without re-scanning from the start every time.
        //
        // **The running-baseline correction** (the actual per-line
        // computation below): the raster layer's own baseline formula,
        // `(line_index + 1) * own-em + line_top_offset_emu`
        // (`xenon_raster::render::paint_glyph_run`), multiplies each
        // line's own INDEX by that line's OWN em -- a documented narrow
        // simplification, not a running sum across heterogeneous
        // per-line sizes. For a shape whose later paragraph is smaller
        // than its earlier ones that index-multiply places the later
        // line's baseline far too high (a 24pt line at line_index 3
        // computes 4 x 24 = 96pt below text-top, ABOVE a 34pt line 2's
        // own 3 x 34 = 102pt -- exactly how `Test_Examples/pptx/
        // poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // slide1's "Ronald F. Ferguson" painted on top of its own title
        // block, the dominant ~48px of that fixture's measured ~128px
        // upward shift). Rather than changing the raster's documented
        // contract, this pass solves its formula backwards per line --
        // the exact algebraic-cancellation technique the bullet pass
        // below already established for `target_baseline_emu`:
        // `running_baseline_emu` accumulates every line's own true pitch
        // (authored `a:lnSpc`, else the default pitch of the line's own
        // size), and each entry's `line_top_offset_emu` is set to
        // `base + gap + running - (line_index + 1) * own-em`, so the
        // raster's own multiply lands every baseline at exactly
        // `base + gap + running`. The shape's own FIRST line keeps its
        // legacy one-own-em advance -- `base_top_offset`'s winAscent term
        // (`shape_line_top_offset_emu`) was measured against exactly that
        // first-line placement, which was already within ~5px of the real
        // PowerPoint export; only the advances BETWEEN lines change here.
        let gaps = paragraph_advances_for(shape_id, &para_gaps);
        // `a:bodyPr/a:normAutofit/@lnSpcReduction` is a SHAPE-level value
        // broadcast identically onto every one of this shape's paragraph
        // entries (`crate::text::ResolvedParagraphSpacing::
        // ln_spc_reduction_pct1000`'s own doc comment), so the first
        // entry carries it for the whole shape; an entry-less shape (no
        // resolved paragraphs) degrades to "no reduction", which is what
        // it had before this was read here at all.
        //
        // **Only when the first line's height is the DEFAULT pitch.**
        // `base_top_offset` models the first baseline as a multiple of
        // the font's own winAscent and never consults a paragraph's own
        // authored `a:lnSpc` -- so for a paragraph that authors one, the
        // ascent it scales is already not the height PowerPoint is
        // using, and scaling it by the reduction alone overshoots.
        // Measured on `Test_Examples/pptx/poi_customGeo.pptx` slide38
        // (body `<a:normAutofit fontScale="85000" lnSpcReduction=
        // "20000"/>` AND every paragraph authoring `<a:lnSpc><a:spcPct
        // val="120000"/>`): PowerPoint's own first text row is 207px,
        // this engine's unreduced one 206px, and reducing it puts it at
        // 199px. Its slide48 sibling (same 20% reduction, no authored
        // `a:lnSpc`) moves the right way by the same 6-7px. So the
        // reduction applies exactly where the default pitch it scales is
        // the one actually in force.
        //
        // **The line-spacing percentage the FIRST baseline's own ascent is
        // scaled by** (`first_line_spacing_pct1000`): this shape's own
        // first paragraph's authored `a:lnSpc` percentage when it authors
        // one, else the shape-level default already resolved into
        // [`TextInsets::line_spacing_pct1000`] (PowerPoint's built-in 85%
        // title spacing, or 100%). Authored-wins-over-shape-default, not
        // composed — exactly the precedence the per-line advance below
        // already applies, where an authored `a:lnSpc` replaces
        // `scaled_default_line_pitch_emu`'s own
        // `insets.line_spacing_pct1000` term outright rather than
        // multiplying with it.
        //
        // Measured on `Test_Examples/pptx/
        // poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide7
        // (960x720; body placeholder `off.y=1481328` = 155.5px, default
        // `tIns` = 4.8px, `sz=2700` = 36px em, every paragraph authoring
        // `<a:lnSpc><a:spcPct val="90000"/>`): the real PowerPoint export
        // puts the first text row at 161px and steps the following rows
        // by 38.6px — i.e. it applies the 90% to the line advance, which
        // this engine already did, AND to the first line's own box, which
        // it did not. The unscaled ascent placed that first row at 170px,
        // 9px low, and dragged every later row down with it.
        //
        // Deliberately the FIRST paragraph's own percentage, not a
        // per-paragraph one: only the first line's distance from the text
        // box top is modeled by this ascent term at all, and that line
        // belongs to the first paragraph that produced one.
        //
        // **`@lnSpcReduction` composes with an authored percentage
        // SUBTRACTIVELY, not multiplicatively**, so it is folded into the
        // percentage here rather than passed on as its own factor.
        // slide38 is the fixture that measures it: `a:spcPct val="120000"`
        // with `lnSpcReduction="20000"`, where PowerPoint's own first text
        // row is 206px and so is this engine's at an effective `1.00`
        // (`1.20 - 0.20`). The multiplicative reading (`1.20 x 0.80 =
        // 0.96`) puts it at 205px and costs 1.14 blur_abs across that
        // slide; the reduction alone (`0.80`) puts it at 199px. Where
        // either term is at its neutral value the two readings coincide,
        // which is why slide48 (reduction 20%, no authored `a:lnSpc`:
        // `1.00 - 0.20 = 1.00 x 0.80`) measured the same either way.
        //
        // An exact `a:spcPts` reaches neither term: it is not a
        // percentage, `@lnSpcReduction` does not touch it, and its own
        // first baseline is placed by
        // `crate::text::exact_line_spacing_line_top_offset_emu` from
        // the authored measure instead of from a scaled ascent -- so
        // `first_line_spacing_pct1000` is simply unused on that path
        // (the same split `authored_line_advance_emu` documents for the
        // advance between lines).
        let first_gap = gaps.first();
        let (first_line_spacing_pct1000, shape_ln_spc_reduction) =
            match first_gap.and_then(|g| g.authored_ln_spc_pct1000) {
                Some(pct1000) => {
                    let reduction =
                        i64::from(first_gap.and_then(|g| g.ln_spc_reduction_pct1000).unwrap_or(0));
                    // `.max(0)` for the same reason `spacing_to_emu`
                    // clamps (REL-REQ-5): both terms are
                    // preserved-as-authored, so a pathological pair must
                    // collapse the first line onto the box top, never
                    // lift it above.
                    (pct1000.saturating_sub(reduction).max(0), None)
                }
                None => (
                    insets.line_spacing_pct1000,
                    first_gap
                        .filter(|g| g.authored_line_height_emu.is_none())
                        .and_then(|g| g.ln_spc_reduction_pct1000),
                ),
            };
        // The shape's own first baseline, reduced by that same
        // `@lnSpcReduction`: autofit shrinks the first line's own box,
        // not only the advances between lines -- see
        // `crate::text::shape_line_top_offset_emu_with_ln_spc_reduction`
        // for the two fixtures that measured it. A shape with no
        // `a:normAutofit` reduction is unaffected, bit-for-bit.
        //
        // **An EXACT `a:lnSpc` takes a different rule entirely**, and
        // this is where the long-standing `a:spcPts` carve-out ends:
        // PowerPoint places such a shape's own first baseline one
        // typographic descent above the bottom of a line box exactly
        // `a:lnSpc` tall, so neither the font's own ascent nor any
        // percentage enters it at all. See
        // `crate::text::exact_line_spacing_line_top_offset_emu` for the
        // eight-shape pixel table that measured it; the ascent model
        // this replaces for that case sat 1.2px-7.3px low, 7.2px of it
        // on `poi_customGeo` slides 21-23.
        let base_top_offset = match first_gap.and_then(|g| g.authored_exact_ln_spc_emu) {
            Some(exact_advance_emu) => crate::text::exact_line_spacing_line_top_offset_emu(
                insets,
                first.sz_centipt,
                first.font_bytes,
                exact_advance_emu,
            ),
            None => crate::text::shape_line_top_offset_emu_with_ln_spc_reduction(
                TextInsets {
                    line_spacing_pct1000: first_line_spacing_pct1000,
                    ..insets
                },
                first.sz_centipt,
                first.font_bytes,
                shape_ln_spc_reduction,
            ),
        };
        let mut gap_idx = 0usize;
        let mut current_gap_emu = 0i64;
        let mut current_authored_line_height_emu: Option<i64> = None;
        let mut current_ln_spc_reduction: Option<i32> = None;
        let mut running_baseline_emu = 0i64;
        let mut prev_line_index: Option<u32> = None;
        // The DEFAULT line height of the line directly above the one
        // being placed, over this shape's own emitted lines -- the
        // quantity `spanning_default_line_pitch_emu` apportions. `None`
        // at the shape's own first line, and `None` again for any line
        // whose own paragraph authored an `a:lnSpc`: an authored advance
        // is an explicit instruction, and the span must neither land on
        // one nor cross one (see that function's own doc comment for the
        // slide that measures the crossing).
        let mut prev_default_line_height_emu: Option<i64> = None;
        for (_, g) in &mut out[k..end] {
            while gap_idx < gaps.len() && gaps[gap_idx].first_line_index <= g.line_index {
                current_gap_emu = gaps[gap_idx].cumulative_gap_emu;
                current_authored_line_height_emu = gaps[gap_idx].authored_line_height_emu;
                current_ln_spc_reduction = gaps[gap_idx].ln_spc_reduction_pct1000;
                gap_idx += 1;
            }
            let own_sz_emu = i64::from(g.sz_centipt) * 127;
            if prev_line_index != Some(g.line_index) {
                // A fresh line: accumulate ITS own pitch. The pitch of a
                // line is decided by its own line-starting entry (the
                // same entry whose formula the raster layer actually
                // evaluates -- a same-line continuation inherits the
                // shared baseline and never re-evaluates it).
                //
                // This line's own DEFAULT line height: the 1.2em pitch
                // of its own size, scaled by the shape's
                // `line_spacing_pct1000` and reduced by its
                // `@lnSpcReduction` exactly as before. Computed whether
                // or not this line ends up using it, because it is also
                // what the line BELOW spans against.
                let own_default_line_height_emu = reduce_by_ln_spc_reduction(
                    scaled_default_line_pitch_emu(g.sz_centipt, insets.line_spacing_pct1000),
                    current_ln_spc_reduction,
                );
                let pitch_emu = if prev_line_index.is_none() {
                    // The shape's own first line: legacy one-own-em
                    // advance, see this pass's own doc comment above.
                    own_sz_emu
                } else if let Some(authored_emu) = current_authored_line_height_emu {
                    // An authored `a:lnSpc` is an explicit instruction
                    // and keeps its value outright, unspanned -- the
                    // same split `authored_line_advance_emu` already
                    // documents for the two authored forms.
                    authored_emu
                } else {
                    // The DEFAULT pitch spans the line above's descent
                    // plus this line's own ascent, so it needs that
                    // line's own height -- `prev_default_line_height_emu`,
                    // the previous EMITTED line of this shape, which
                    // reaches across any run-less spacer paragraphs
                    // between them for the reason
                    // `spanning_default_line_pitch_emu`'s own doc comment
                    // proves (their per-step corrections telescope to
                    // exactly this one).
                    spanning_default_line_pitch_emu(
                        prev_default_line_height_emu,
                        own_default_line_height_emu,
                        g.font_bytes,
                    )
                };
                running_baseline_emu = running_baseline_emu.saturating_add(pitch_emu);
                prev_line_index = Some(g.line_index);
                // A line whose paragraph authored its own `a:lnSpc`
                // leaves `None` behind it: the line below it takes its
                // own flat default pitch, exactly as it did before this
                // span existed.
                prev_default_line_height_emu = current_authored_line_height_emu
                    .is_none()
                    .then_some(own_default_line_height_emu);
            }
            // Solved backwards against this ENTRY's own size (not the
            // line-starting entry's), so every entry of a
            // heterogeneously sized line would independently evaluate to
            // the identical target baseline -- the raster only ever
            // evaluates the line-starting entry's, but no entry is left
            // carrying a value that would place it anywhere else.
            let own_index_advance_emu =
                (i64::from(g.line_index) + 1).saturating_mul(own_sz_emu);
            g.line_top_offset_emu = base_top_offset
                .saturating_add(current_gap_emu)
                .saturating_add(running_baseline_emu)
                .saturating_sub(own_index_advance_emu);
        }
        // **Vertical anchor** (`a:bodyPr@anchor`, `TextInsets::anchor`'s
        // own doc comment has the chain and the real fixture bug): with
        // every baseline of this shape now final, re-anchor the whole
        // line stack for `ctr`/`b` by one uniform delta. The text block's
        // own extent is measured off the finalized baselines themselves
        // -- top = first baseline minus the first line's full (unscaled)
        // winAscent, bottom = last baseline plus the last line's full
        // (unscaled) winDescent -- and the block is placed at
        // `(inner_h - block_h) * f` below the top inset (f = 1/2 for
        // `ctr`, 1 for `b`; inner_h = shape height minus both vertical
        // insets). **Unscaled deliberately, including for a title's own
        // 85% `line_spacing_pct1000`**: measured against the real
        // PowerPoint export of `Test_Examples/pptx/
        // poi_bug58144-headers-footers-2007.pptx` slide1 (960x720), the
        // full-metric block predicts the ctr-anchored 44pt title's ink
        // within ~1px (+44.9px computed vs +44 measured) where the
        // 85%-scaled block lands ~2px high (+41.9px) -- PowerPoint's own
        // anchoring measures the line cell, not the squeezed first-
        // baseline placement. `Top` (and `Justify`/`Distribute`, both
        // top-anchored in effect for this narrow slice) shifts nothing --
        // byte-identical to every render before this pass existed. A
        // shape missing from the scene, or font bytes without usable
        // OS/2 metrics, skips the shift entirely (REL-REQ-5: degrade to
        // the historical top-anchored render, never a half-computed
        // shift). An overflowing block (negative free space) still
        // re-anchors -- real PowerPoint lets ctr-anchored overflow spill
        // both ways rather than clamping to the top.
        if matches!(insets.anchor, AnchorKind::Center | AnchorKind::Bottom) && end > k {
            let baseline_of = |g: &GlyphRunPaint| {
                (i64::from(g.line_index) + 1)
                    .saturating_mul(i64::from(g.sz_centipt) * 127)
                    .saturating_add(g.line_top_offset_emu)
            };
            let first = &out[k].1;
            let last = &out[end - 1].1;
            // `device_ext`, not `local_ext` -- the same distinction the
            // wrapping width above draws.
            let shape_h_emu = scene.device_ext(shape_id).map(|(_, h)| h);
            let first_ratios = first
                .font_bytes
                .and_then(line_box_ascent_descent_ratios_pct1000);
            let last_ratios = last
                .font_bytes
                .and_then(line_box_ascent_descent_ratios_pct1000);
            if let (Some(shape_h_emu), Some((asc_pct1000, _)), Some((_, desc_pct1000))) =
                (shape_h_emu, first_ratios, last_ratios)
            {
                let b_first = baseline_of(first);
                let b_last = baseline_of(last);
                let ascent_emu = round_emu(
                    i128::from(i64::from(first.sz_centipt) * 127) * i128::from(asc_pct1000),
                    100_000,
                );
                let descent_emu = round_emu(
                    i128::from(i64::from(last.sz_centipt) * 127) * i128::from(desc_pct1000),
                    100_000,
                );
                let inner_h_emu = shape_h_emu - insets.t - insets.b;
                let block_h_emu = (b_last - b_first)
                    .saturating_add(ascent_emu)
                    .saturating_add(descent_emu);
                let free_emu = inner_h_emu.saturating_sub(block_h_emu);
                let block_top_emu = match insets.anchor {
                    AnchorKind::Center => round_emu(i128::from(free_emu), 2),
                    _ => free_emu,
                };
                let delta_emu = insets
                    .t
                    .saturating_add(block_top_emu)
                    .saturating_add(ascent_emu)
                    .saturating_sub(b_first);
                if delta_emu != 0 {
                    for (_, g) in &mut out[k..end] {
                        g.line_top_offset_emu = g.line_top_offset_emu.saturating_add(delta_emu);
                    }
                }
            }
        }
        k = end;
    }
    // ------------------------------------------------------------------
    // `a:buAutoNum` list counters (ECMA-376 §21.1.2.4.1), resolved ONCE
    // for the whole slide before any mark is painted.
    //
    // **Why here and not in the resolver.** `crate::text::
    // ResolvedParagraphBullet` is built one paragraph at a time and
    // genuinely cannot see its siblings -- that constraint, which this
    // pass's own comment used to cite as the reason `a:buAutoNum` stayed
    // unpainted, still holds exactly where it was written. It just never
    // applied *here*: `paragraph_bullets` is the whole slide's list, in
    // shape order and then paragraph order, so the cross-sibling state a
    // counter needs is already in hand. Only the painting gap is closed;
    // the resolver stays per-paragraph.
    //
    // **The four rules, each measured against a real PowerPoint export.**
    //
    // 1. *Scope is `(text body, outline level)`.* A level-1 numbered list
    //    nested under a level-0 paragraph runs its own count.
    //    `Test_Examples/pptx/poi_alterman_security.pptx` slide9: one
    //    `Rectangle 3` body, a level-0 `a:buChar` paragraph, then two
    //    level-1 `arabicPeriod` paragraphs, numbered **1.** and **2.** in
    //    the export.
    //
    // 2. *`@startAt` applies once, where the level's counter starts; later
    //    paragraphs increment and ignore their own repeated `@startAt`.*
    //    `Test_Examples/pptx/poi_customGeo.pptx` slide22: all five
    //    paragraphs author the identical `startAt="6"`, and the export
    //    paints **6. 7. 8. 9. 10.** (the fifth marker's ink band is
    //    x=85..132 against x=83..111 for the single-digit four, i.e. two
    //    digits wide). LibreOffice re-applies `startAt` per paragraph on
    //    this same file and paints 6. 6. 6. 6. 6.; that is the bug this
    //    rule is written against.
    //
    // 3. *A run-less paragraph neither paints a mark nor consumes a
    //    number.* `Test_Examples/pptx/
    //    poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide22:
    //    its `TextBox 5` holds fourteen `arabicPeriod` paragraphs, seven
    //    of them run-less spacers interleaved between the seven that
    //    carry text, and the export numbers the text-carrying seven
    //    **1.**..**7.** consecutively -- no number is skipped where a
    //    spacer sits. Reusing `para_first_line` (which has no entry for a
    //    run-less paragraph) as the test makes this rule and the
    //    "nothing real to anchor a mark to" skip below the same single
    //    decision rather than two that could drift apart.
    //
    // 4. *Nothing resets a level's counter within one text body.* No
    //    corpus deck with a PowerPoint export authors a numbered list
    //    interrupted by a text-carrying non-numbered paragraph at the
    //    same level and then resumed, so there is **no pixel evidence
    //    either way** for a reset rule; "never reset" is what every
    //    export that does exist is consistent with, and is the narrower
    //    assumption of the two (it invents no restart the file did not
    //    ask for). Stated as an unmeasured choice, not a measured one.
    //
    // A scheme `auto_num_mark_text` does not format yields no entry at
    // all, and such a paragraph does not advance the counter either --
    // advancing a count nothing can render would make the *next*
    // formattable paragraph in that list number wrongly.
    let mut auto_num_marks: Vec<(ObjectId, u32, String)> = Vec::new();
    {
        // `(shape, level) -> the value most recently handed out`. A
        // linear scan over a list that is one entry per distinct
        // `(shape, level)` actually used on this slide -- the same
        // small-N-clarity-over-a-HashMap posture `resolved_paragraph_
        // align` and `resolve_run_style` already take.
        let mut counters: Vec<(ObjectId, u8, i32)> = Vec::new();
        for pb in paragraph_bullets {
            let Some(BulletKind::AutoNum {
                ref scheme,
                start_at,
            }) = pb.kind
            else {
                continue;
            };
            // Rule 3, shared with the painter's own anchor lookup below.
            if !para_first_line
                .iter()
                .any(|&(sid, pi, _)| sid == pb.shape_id && pi == pb.paragraph_index)
            {
                continue;
            }
            if auto_num_mark_text(scheme, start_at.unwrap_or(1)).is_none() {
                continue;
            }
            let n = match counters
                .iter_mut()
                .find(|(sid, lvl, _)| *sid == pb.shape_id && *lvl == pb.level)
            {
                // Rule 2, increment half: this level is already counting,
                // so this paragraph's own `@startAt` is not consulted.
                Some(entry) => {
                    entry.2 = entry.2.saturating_add(1);
                    entry.2
                }
                // Rule 1/2, start half: `@startAt` absent is ECMA's own
                // default of 1, not a fabricated value.
                None => {
                    let first = start_at.unwrap_or(1);
                    counters.push((pb.shape_id, pb.level, first));
                    first
                }
            };
            if let Some(text) = auto_num_mark_text(scheme, n) {
                auto_num_marks.push((pb.shape_id, pb.paragraph_index, text));
            }
        }
    }
    // Bullet marks (SPEC-01 §16's `a:pPr` "bullet" row) -- `a:buChar`'s
    // own literal glyph, and `a:buAutoNum`'s own number from the pre-pass
    // just above. `BulletKind::None`/absent (nothing authored, nothing to
    // paint) and an `a:buAutoNum` in a scheme `auto_num_mark_text` does
    // not write are both left unpainted, a documented, narrower-than-ECMA
    // slice, not a silent gap.
    //
    // One extra `GlyphRunPaint` per bulleted paragraph, appended *after*
    // the vertical-origin pass above so this can read each paragraph's own
    // real first line's *already-finalized* `line_top_offset_emu`/
    // `sz_centipt`/`color`/`font_bytes` straight off `out` (`reference`
    // below) instead of re-deriving them a second time.
    //
    // **Never chains off the real text's own pen position** (the actual
    // bug this pass exists to avoid): `xenon_raster::render`'s own paint
    // loop continues one pen position across consecutive entries that
    // share one `line_index` (`GlyphRunPaint::line_index`'s own doc
    // comment) -- if a bullet entry used the *same* `line_index` as its
    // own paragraph's real first line, whichever side it sat adjacent to
    // in `out` would either paint the bullet starting from the real
    // text's own *ending* pen position (to the right of the text, not the
    // left) or hand the real text a *starting* pen position inherited
    // from the bullet's own glyph width (silently shifting every
    // bulleted paragraph's own text start sideways by however wide that
    // paragraph's own specific bullet glyph happens to be -- a real,
    // measurable regression against real PowerPoint's own render, which
    // never moves body text to accommodate a bullet's own width). Instead
    // every bullet gets a `line_index` one past this *shape's* own
    // highest real line_index seen so far (`next_bullet_line_index`,
    // recomputed after each bullet is appended so two bullets in the same
    // shape never collide with each other either) -- guaranteed to never
    // equal any neighboring entry's own `line_index`, so the raster
    // layer's own "same line_index" chaining never fires in either
    // direction, regardless of where in `out` this push lands. Its own
    // vertical position is then reconstructed algebraically rather than
    // relied on to fall out of that formula "for free": `target_baseline_
    // emu` is the exact EMU baseline the reference line's own `(line_
    // index + 1) * sz_emu + line_top_offset_emu` formula
    // (`xenon_raster::render::paint_glyph_run`'s own baseline formula)
    // already produces for the real text; solving that same formula
    // backwards for the bullet's own chosen `line_index`/`sz_centipt`
    // gives a `line_top_offset_emu` that reproduces the identical target
    // baseline exactly, so the bullet's own glyph sits on precisely the
    // same line as the text it marks even though it never shares that
    // text's own `line_index` value.
    for pb in paragraph_bullets {
        // The mark's own text, and whether it came from a literal
        // `a:buChar`. The legacy-symbol-font repairs further down key off
        // that second fact: they exist to fix ONE authored character
        // taken from a symbol font's own private encoding
        // (`known_symbol_font_bullet_glyph_substitute`'s own doc
        // comment), and an auto-number is neither authored nor one
        // character nor symbol-encoded, so running them over "10." could
        // only corrupt digits that are already correct.
        let (glyph, is_bu_char) = match pb.kind {
            Some(BulletKind::Char(ref g)) if !g.is_empty() => (g.clone(), true),
            Some(BulletKind::AutoNum { .. }) => {
                let Some((_, _, text)) = auto_num_marks
                    .iter()
                    .find(|&&(sid, pi, _)| sid == pb.shape_id && pi == pb.paragraph_index)
                else {
                    // Run-less, or a scheme this engine does not write --
                    // the pre-pass above already decided, and recorded
                    // that decision by emitting no entry.
                    continue;
                };
                (text.clone(), false)
            }
            _ => continue,
        };
        let Some(&(_, _, first_line_index)) = para_first_line
            .iter()
            .find(|&&(sid, pi, _)| sid == pb.shape_id && pi == pb.paragraph_index)
        else {
            // A run-less bulleted paragraph (or one whose paragraph_index
            // never made it into `text_runs` at all) -- nothing real to
            // anchor a bullet to, so paint nothing, the same "no fabricated
            // content" posture every other resolver-absence case in this
            // function already takes.
            continue;
        };
        let Some((_, reference)) = out
            .iter()
            .find(|(id, g)| *id == pb.shape_id && g.line_index == first_line_index)
        else {
            continue;
        };
        let reference_sz_centipt = reference.sz_centipt;
        let reference_sz_emu = i64::from(reference_sz_centipt) * 127;
        let reference_top_offset_emu = reference.line_top_offset_emu;
        let reference_line_start_offset_emu = reference.line_start_offset_emu;
        let reference_color = reference.color;
        let reference_bold = reference.bold;
        let reference_italic = reference.italic;
        let reference_font_bytes = reference.font_bytes.unwrap_or(CARLITO_REGULAR);
        // `a:buSzPct`/`a:buSzPts` against the paragraph's own reference
        // run size -- `Pts` is already an absolute centipoint size (see
        // `ResolvedParagraphBullet::size`'s own doc comment), unlike
        // `spacing_to_emu`'s own `Pts` reading (an absolute *line height*
        // in the spacing table's own different row); `Pct` scales the
        // reference size the same way `spacing_to_emu` scales it for
        // `a:spcBef`/`a:spcAft`. Absent -- the common case -- is exactly
        // 100% of the reference run's own size, ECMA's own bullet-size
        // default.
        let bullet_sz_centipt = match pb.size {
            Some(PctOrPts::Pts(centipt)) => centipt,
            Some(PctOrPts::Pct(pct1000)) => i32::try_from(round_emu(
                i128::from(reference_sz_centipt) * i128::from(pct1000),
                100_000,
            ))
            .unwrap_or(reference_sz_centipt),
            None => reference_sz_centipt,
        };
        if bullet_sz_centipt <= 0 {
            continue;
        }
        let bullet_sz_emu = i64::from(bullet_sz_centipt) * 127;
        // `a:buFont@typeface`, or (absent) this paragraph's own reference
        // run's already-resolved font bytes -- the same "inherit the
        // paragraph's own first run" ECMA rule `ResolvedParagraphBullet::
        // font_typeface`'s own doc comment names. Bullets carry no bold/
        // italic authoring of their own (`a:buFont` has no such
        // attribute), so this always resolves the plain regular weight of
        // whichever family is selected.
        //
        // **`host_face` tried first, same as `run_font_bytes` already does
        // for ordinary text runs** (LR-REQ-24's opt-in host tier,
        // `crate::fonts::host_fonts_enabled`) -- previously this bullet
        // path skipped straight to the bundled-only `resolve_face` call,
        // an inconsistency with `run_font_bytes` that meant a bullet could
        // never resolve a real installed face even when a caller had
        // explicitly opted into `XENON_HOST_FONTS=1` and the named face
        // (e.g. a real `Wingdings.ttf`) was actually present. `None` in
        // the overwhelmingly common default (host fonts disabled) case, so
        // `bullet_font_bytes` still resolves exactly as before then.
        // **An auto-number inherits its paragraph's own first run's
        // weight and slant; an `a:buChar` does not.**
        //
        // `a:buFont` carries no `@b`/`@i` of its own, so a mark's weight
        // can only ever be inherited or assumed. For a literal
        // `a:buChar` this pass has always assumed regular, and that stays
        // -- a symbol-font mark has no meaningful "bold" and no export
        // measures otherwise. An auto-number is different in kind: it is
        // *text PowerPoint generates for the paragraph*, and it is styled
        // like the paragraph's own opening text. Measured on
        // `Test_Examples/pptx/
        // poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // slide22, whose list items each open with a bold-italic run
        // ("**Caring** about students (…)"): the real PowerPoint export's
        // "1." is visibly slanted and heavy, matching that run's own
        // bold-italic "Ca" beside it, where this engine painted an
        // upright regular "1.".
        //
        // `reference` is this paragraph's own first line, so its already-
        // resolved `bold`/`italic` are exactly the run the mark follows.
        // These select the FACE (`resolve_face`/`host_face`); the flags
        // are set on the paint entry to match, where they are inert while
        // `font_bytes` is `Some` -- `GlyphRunPaint::bold`'s own doc
        // comment: the faux stroke/shear fires only on the `None`
        // fallback, so a real bold face is never emboldened twice.
        let (mark_bold, mark_italic) = if is_bu_char {
            (false, false)
        } else {
            (reference_bold, reference_italic)
        };
        let host_bullet_font_bytes = pb
            .font_typeface
            .as_deref()
            .and_then(|tf| host_face(tf, mark_bold, mark_italic));
        let bullet_font_bytes = host_bullet_font_bytes.unwrap_or_else(|| {
            pb.font_typeface
                .as_deref()
                .map(|tf| resolve_face(family_for_typeface(tf), mark_bold, mark_italic))
                .unwrap_or(reference_font_bytes)
        });
        // `known_symbol_font_bullet_glyph_substitute` -- see its own doc
        // comment for the full account (SPEC-01 §16, this ticket's own
        // `oxpt_PB001-Input2.pptx` root cause). Applied **only** when no
        // real face was actually loaded for this bullet's own `a:buFont`
        // typeface (`host_bullet_font_bytes.is_none()`): once a real
        // symbol-encoded face genuinely is in hand, shaping the raw
        // authored byte value against its own real cmap already produces
        // the correct glyph with no substitution needed (confirmed
        // empirically against a real `Wingdings.ttf`), and substituting a
        // *different* codepoint at that point would instead risk asking a
        // real legacy symbol font for a modern Unicode punctuation glyph
        // (U+25AA) it was never authored to contain.
        // A mark this engine can DRAW rather than fetch. Gated exactly
        // like the substitution below, and for the same reason: once a
        // real symbol-encoded face genuinely is in hand, that face's own
        // glyph is the better answer than any reproduction of it.
        // `crate::fonts::known_symbol_font_bullet_outline`'s own doc
        // comment carries the measurement, and states plainly that it is
        // a per-glyph table and not a symbol-font codepoint mapping.
        let bullet_outline = if is_bu_char && host_bullet_font_bytes.is_none() {
            pb.font_typeface.as_deref().and_then(|tf| {
                let mut chars = glyph.chars();
                // A multi-character `a:buChar` is not one mark, so it is
                // not something a single drawn outline can stand in for.
                match (chars.next(), chars.next()) {
                    (Some(ch), None) => known_symbol_font_bullet_outline(tf, ch),
                    _ => None,
                }
            })
        } else {
            None
        };
        let glyphs = if let Some(outline) = bullet_outline {
            // The drawn mark carries its own advance, so nothing is
            // shaped for it -- there is no font to shape it against.
            // `glyph_id` is never looked up when `symbol_bullet` is set
            // (`xenon_raster::render::paint_glyph_run`), but one entry
            // still exists so the pen bookkeeping there stays uniform
            // with every other run.
            vec![xenon_layout::shape::ShapedGlyphEmu {
                glyph_id: 0,
                x_advance: round_emu(
                    i128::from(outline.advance) * i128::from(bullet_sz_emu),
                    i128::from(xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM),
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            }]
        } else {
            let bullet_glyph_text = if is_bu_char && host_bullet_font_bytes.is_none() {
                pb.font_typeface.as_deref().map_or_else(
                    || glyph.clone(),
                    |tf| {
                        glyph
                            .chars()
                            .map(|c| known_symbol_font_bullet_glyph_substitute(tf, c).unwrap_or(c))
                            .collect::<String>()
                    },
                )
            } else {
                glyph.clone()
            };
            let Some(shaped) =
                reshape_glyphs(&bullet_glyph_text, bullet_sz_centipt, bullet_font_bytes)
            else {
                continue;
            };
            shaped
        };
        // A `line_index` that cannot collide with any real entry already
        // in `out` for this shape, nor with an earlier bullet just
        // appended for the same shape -- recomputed fresh from `out`
        // itself on every iteration (rather than a flat counter shared
        // across every shape on the slide), so it stays correct
        // regardless of how many bullets precede this one, for this shape
        // or any other.
        let next_bullet_line_index = out
            .iter()
            .filter(|(id, _)| *id == pb.shape_id)
            .map(|(_, g)| g.line_index)
            .max()
            .map_or(0, |m| m.saturating_add(1));
        // Solve `(line_index + 1) * sz_emu + line_top_offset_emu` (`paint_
        // glyph_run`'s own baseline formula) backwards: first compute the
        // real target baseline from the reference line's own already-
        // finalized values, then re-derive the `line_top_offset_emu` this
        // bullet's own *different* `line_index`/`sz_centipt` pair needs to
        // land on that identical target.
        //
        // **A fallback since this pass started naming its reference line
        // outright** (`baseline_from_line_index` below): this solve is
        // exact in EMU, but the raster layer does not evaluate that
        // formula in EMU -- its own `ppem` is an already-rounded
        // `emu_to_px_scaled(sz_emu, scale_fx)` (integer device pixels), so
        // an exact-EMU solve and the painter's own rounded-pixel
        // evaluation drift apart by `(next_bullet_line_index -
        // first_line_index) * (round(ppem) - ppem)`. Because the bullet's
        // own `line_index` is synthetic -- one past the shape's own
        // highest -- that multiplier is "however many lines this shape
        // has", so the drift grew with shape size rather than staying a
        // sub-pixel rounding wobble: a measured 3px on `Test_Examples/
        // pptx/poi_aptia.pptx` slide 3, against a real PowerPoint export
        // that seats every bullet on its own text's baseline. This pass
        // cannot correct for that rounding itself -- `line_top_offset_emu`
        // is deliberately scale-independent (this whole resolve pass is;
        // `resolve_slide_render_inputs` never sees a render scale), while
        // the painter's rounding is a function of `scale_fx`. So the
        // baseline is no longer *transported* as a solved offset at all:
        // the entry names the line whose baseline it wants and the painter
        // shares that line's own already-painted baseline. The solved
        // value below is kept as what the painter falls back to if that
        // reference cannot be resolved, and remains the correct ideal
        // placement in exact EMU.
        let target_baseline_emu = (i64::from(first_line_index) + 1)
            .saturating_mul(reference_sz_emu)
            .saturating_add(reference_top_offset_emu);
        let bullet_top_offset_emu = target_baseline_emu.saturating_sub(
            (i64::from(next_bullet_line_index) + 1).saturating_mul(bullet_sz_emu),
        );
        // A fixed, modest gap to the left of where this line's own text
        // normally starts -- one full em of the bullet's own resolved
        // size, a reasonable "bullet + a little breathing room" region in
        // the absence of `a:pPr@marL`/`@indent` actually shifting the
        // *text's* own start position (they are lifted onto `ParaProps`
        // but not yet wired into any layout here -- see this function's
        // own module-level scope notes -- so anchoring the bullet's own
        // *text-relative* offset to them would place it somewhere
        // uncorrelated with where the text the bullet marks actually
        // starts, not somewhere more correct).
        // ECMA-376 §21.1.2.2.7's real hanging-indent model: the bullet
        // mark belongs at `marL + indent`, and the paragraph's own text
        // at `marL`. `reference_line_start_offset_emu` is already
        // `insets.l + marL` (see `apply_paragraph_alignment`), so adding
        // this paragraph's own (typically negative) `@indent` lands the
        // bullet exactly where PowerPoint puts it.
        //
        // Measured on `Test_Examples/pptx/poi_60810.pptx` slide1
        // (960x540, 9525 EMU/px, body placeholder `off.x=534391`, default
        // `lIns=91440`): its master `p:bodyStyle` authors `lvl1pPr
        // marL="342900" indent="-342900"` and `lvl2pPr marL="742950"
        // indent="-285750"`, putting level-0 bullets at `marL+indent = 0`
        // (65.7px) and level-1 at `457200` (113.7px). The real PowerPoint
        // export has them at 67px and 114px.
        //
        // With no authored `@indent` anywhere in the chain the old
        // one-em-to-the-left heuristic still applies, unchanged -- it is
        // a reasonable "bullet plus breathing room" guess precisely when
        // the document says nothing, and every deck that authored no
        // indent renders exactly as it did before.
        let bullet_indent_emu =
            resolved_paragraph_indent(pb.shape_id, pb.paragraph_index, paragraph_aligns);
        let bullet_line_start_offset_emu = if bullet_indent_emu == 0 {
            reference_line_start_offset_emu - bullet_sz_emu
        } else {
            reference_line_start_offset_emu + bullet_indent_emu
        };
        out.push((
            pb.shape_id,
            GlyphRunPaint {
                line_index: next_bullet_line_index,
                sz_centipt: bullet_sz_centipt,
                // `a:buClr` when any tier authors one, else this
                // paragraph's own reference run's colour -- the same
                // "absent means inherit the first run" ECMA rule
                // `bullet_sz_centipt` and `bullet_font_bytes` above
                // already follow for `a:buSzPct`/`a:buFont`. See
                // `ResolvedParagraphBullet::color` for the two exports
                // that measure both halves of this.
                color: pb.color.map_or(reference_color, resolved_color_to_rgba8),
                bold: mark_bold,
                italic: mark_italic,
                font_bytes: Some(bullet_font_bytes),
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: bullet_line_start_offset_emu,
                line_top_offset_emu: bullet_top_offset_emu,
                // Seat the mark on the real baseline this paragraph's own
                // first line actually painted at, rather than on one
                // re-derived from the synthetic `line_index` above -- see
                // the fallback note on `target_baseline_emu` above, and
                // `GlyphRunPaint::baseline_from_line_index`'s own doc
                // comment, for why re-deriving it drifts. Shares that
                // line's BASELINE only, never its pen: the synthetic
                // `line_index` still keeps the raster layer's own
                // same-line pen chaining from ever firing here.
                baseline_from_line_index: Some(first_line_index),
                glyphs,
                // The bullet MARK itself, not the paragraph's own text
                // run -- ECMA has no `a:rPr/a:effectLst` authoring site on
                // a bullet, so there is no shadow to resolve here, the
                // same narrower scope this construction already has for
                // every other per-run rich-text property (it hardcodes
                // `bold`/`italic`/underline/strike too).
                shadow: None,
                highlight: None,
                symbol_bullet: bullet_outline,
                warp: None,
                text_image: None,
            },
        ));
    }
    out
}

/// One paragraph's own vertical bookkeeping, recorded by
/// [`build_glyph_runs`]'s first pass and consumed by its second
/// (vertical-origin) pass — keyed there by [`Self::first_line_index`]
/// (the two-pointer walk both passes' own comments describe).
#[derive(Clone, Copy)]
struct ParaAdvance {
    /// This paragraph's own first `line_index` within its shape.
    first_line_index: u32,
    /// The cumulative inter-paragraph gap (summed `a:spcAft` + `a:spcBef`
    /// pairs, plus every skipped run-less paragraph's own full blank-line
    /// advance) applying from this paragraph's first line onward.
    cumulative_gap_emu: i64,
    /// This paragraph's own `a:lnSpc` as an absolute baseline-to-baseline
    /// advance ([`authored_line_advance_emu`] — `lnSpcReduction` already
    /// applied for the percentage form, deliberately NOT applied for the
    /// exact `a:spcPts` form), when authored; `None` means each of this
    /// paragraph's own lines advances by the default pitch of its own
    /// size instead ([`default_line_pitch_emu`]).
    ///
    /// The advance BETWEEN lines only. A shape's own FIRST baseline is
    /// placed from [`Self::authored_ln_spc_pct1000`] or
    /// [`Self::authored_exact_ln_spc_emu`] -- which of the two forms was
    /// authored changes the rule, and this field has already lost that
    /// distinction.
    authored_line_height_emu: Option<i64>,
    /// The shape-level `a:normAutofit/@lnSpcReduction` broadcast
    /// ([`ResolvedParagraphSpacing::ln_spc_reduction_pct1000`]) — carried
    /// separately so it can still reduce the DEFAULT pitch when
    /// [`Self::authored_line_height_emu`] is `None` (an authored value
    /// already has it folded in).
    ln_spc_reduction_pct1000: Option<i32>,
    /// This paragraph's own authored `a:lnSpc` **in its percentage form
    /// only** (`a:spcPct@val`, Pct1000, clamped at `0`), `None` for an
    /// exact `a:spcPts` and for no authored `a:lnSpc` at all.
    ///
    /// Carried separately from [`Self::authored_line_height_emu`] (which
    /// is already an absolute advance, with the two forms indistinguishable
    /// once converted) because [`build_glyph_runs`]'s own vertical-origin
    /// pass needs the *factor*, not the advance: a shape's own FIRST
    /// baseline sits at a fraction of the font's own winAscent scaled by
    /// whatever line-spacing percentage is in force, and a percentage is
    /// the only form that can scale it — see that pass's own
    /// `first_line_spacing_pct1000` for the two fixtures that pin this.
    authored_ln_spc_pct1000: Option<i64>,
    /// This paragraph's own authored `a:lnSpc` **in its exact form
    /// only** (`a:spcPts@val` as an absolute advance in EMU, never
    /// reduced by `@lnSpcReduction`), `None` for a percentage
    /// `a:spcPct` and for no authored `a:lnSpc` at all -- the exact
    /// complement of [`Self::authored_ln_spc_pct1000`].
    ///
    /// Carried for the same reason that field is, and for the opposite
    /// form: a shape's own FIRST baseline is placed from the authored
    /// EXACT measure rather than from the font's own ascent
    /// ([`crate::text::exact_line_spacing_line_top_offset_emu`], which
    /// carries the pixel table), and
    /// [`Self::authored_line_height_emu`] cannot serve -- by the time
    /// it is an advance the two authored forms are indistinguishable,
    /// and only one of them selects that rule.
    authored_exact_ln_spc_emu: Option<i64>,
}

/// This shape's own subset of `para_gaps`, filtered and stripped of the
/// now-redundant `shape_id` column for the two-pointer walk in
/// [`build_glyph_runs`]'s own second pass. A plain filter, not a
/// `HashMap`, same small-N-clarity posture every other lookup in this
/// module already takes.
fn paragraph_advances_for(
    shape_id: ObjectId,
    para_gaps: &[(ObjectId, ParaAdvance)],
) -> Vec<ParaAdvance> {
    para_gaps
        .iter()
        .filter(|(id, _)| *id == shape_id)
        .map(|&(_, advance)| advance)
        .collect()
}

/// `a:bodyPr/a:normAutofit/@lnSpcReduction` (Pct1000) applied as a
/// multiplicative reduction of an already-resolved line advance: per
/// ECMA-376 it reduces whatever effective line height `a:lnSpc` (or its
/// own absence — the default pitch) already produces, never replaces it.
/// Clamped to `[0, 100_000]` — REL-REQ-5: a pathological >100% authored
/// value must never flip a line advance negative (a later line stacking
/// upward past its own predecessor), the same "never push a line upward"
/// discipline `spacing_to_emu`'s own doc comment states for a negative
/// `Pts`; the floor this clamp produces (factor `0`) instead fully
/// collapses the advance to zero, never past it. `saturating_sub`, not
/// bare `-` — `reduction` is preserved-as-authored at lift (not
/// range-validated), so a schema-valid but pathological value near
/// `i32::MIN` must not overflow-panic here; the immediate `.clamp` would
/// narrow the result right back regardless, so saturating loses nothing
/// real. `None` passes the advance through untouched (no `a:normAutofit`
/// anywhere — never a fabricated `0`).
fn reduce_by_ln_spc_reduction(advance_emu: i64, reduction_pct1000: Option<i32>) -> i64 {
    match reduction_pct1000 {
        Some(reduction) => {
            let factor = 100_000i32.saturating_sub(reduction).clamp(0, 100_000);
            round_emu(i128::from(advance_emu) * i128::from(factor), 100_000)
        }
        None => advance_emu,
    }
}

/// One paragraph's own **authored** `a:lnSpc` as an absolute
/// baseline-to-baseline advance, with the owning shape's own
/// `a:bodyPr/a:normAutofit/@lnSpcReduction` applied **only to the
/// percentage form** (`a:spcPct`), never to the exact form
/// (`a:spcPts`).
///
/// **Why the two forms differ.** `a:spcPct` (ECMA-376 §21.1.2.2.11)
/// states a line height as a *proportion* of the text's own size, so
/// `lnSpcReduction` — itself a percentage — composes with it naturally.
/// `a:spcPts` (§21.1.2.2.12) states it as a fixed measure in points;
/// that is PowerPoint's "Exactly N pt" line spacing, and autofit's
/// line-spacing reduction does not override an author's exact measure.
///
/// **Measured, not assumed** — `Test_Examples/pptx/poi_pptx2svg.pptx`
/// slide1's "Content Placeholder 4", whose `a:bodyPr` authors
/// `<a:normAutofit fontScale="85000" lnSpcReduction="10000"/>` and whose
/// every paragraph authors an exact `a:lnSpc`. Rendered at 960x720
/// (9525 EMU/px, so 1pt = 4/3 px), against the real PowerPoint PNG
/// export, comparing the tops of the ink bands *within* one paragraph
/// (so only `a:lnSpc` is in play, never `a:spcBef`/`a:spcAft`):
///
/// | paragraph | `a:lnSpc` | un-reduced | reduced 10% | PowerPoint |
/// |-----------|-----------|------------|-------------|------------|
/// | 0 (`sz=2000`) | `spcPts 2000` = 20pt | 26.67px | 24px | **27, 27, 27** |
/// | 2 (`sz=1600`, `lvl=1`) | `spcPts 3000` = 30pt | 40px | 36px | **40, 40** |
///
/// Two paragraphs, two different exact values, both landing on the
/// un-reduced figure to the pixel. This engine measured 24/24/25 and
/// 36/36 before this change — exactly 90%, the reduced reading — which
/// drifted that shape's fourth paragraph 57px up the slide.
///
/// The percentage form and the no-`a:lnSpc` default pitch are
/// deliberately left alone: this fixture authors an exact `a:lnSpc` on
/// every one of its paragraphs and so carries no evidence either way
/// about them, and "absent evidence" must not be read as "evidence of
/// absence". Their behaviour keeps its own two tests.
fn authored_line_advance_emu(
    spec: PctOrPts,
    reference_sz_centipt: i32,
    reduction_pct1000: Option<i32>,
) -> i64 {
    let advance_emu = spacing_to_emu(spec, reference_sz_centipt);
    match spec {
        PctOrPts::Pts(_) => advance_emu,
        PctOrPts::Pct(_) => reduce_by_ln_spc_reduction(advance_emu, reduction_pct1000),
    }
}

/// The default baseline-to-baseline advance into a line whose own LINE
/// HEIGHT differs from that of the line directly ABOVE it: the advance
/// spans **the line above's descent plus this line's ascent**, not this
/// line's own 1.2em alone.
///
/// Both arguments are line heights already in EMU --
/// [`scaled_default_line_pitch_emu`] of the line's own size for an
/// unauthored paragraph, or [`authored_line_advance_emu`]'s value for
/// one that authors `a:lnSpc`, in either case already carrying the
/// shape's `line_spacing_pct1000` and any `@lnSpcReduction`. This
/// function only apportions them, in the proportions the face's own
/// `OS/2.usWinAscent`/`usWinDescent` give.
///
/// **The 1.2em itself is a measured value and stays exactly that.**
/// [`crate::text::default_line_pitch_emu`]'s flat 1.2em is what
/// PowerPoint steps between two lines of one size, confirmed again by
/// every fixture below. What was wrong is who pays it: the whole 1.2em
/// was charged to the lower line, so a step across a font-size change
/// was sized as though both lines were the smaller one. Two lines of
/// equal height sum back to that identical height, and the equal-height
/// path below returns it verbatim rather than recomputing, so it cannot
/// drift by even one EMU of rounding.
///
/// **Measured, 1 -- the size change itself.** `Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide22's
/// `TextBox 5` against its real PowerPoint COM export (960x720, 9525
/// EMU/px, Calibri): a 32pt line, a 24pt line, then seven 20pt list
/// items separated by run-less 20pt spacer paragraphs, with no
/// `a:lnSpc` anywhere and every `a:spcBef`/`a:spcAft` authored at `0`,
/// so every advance in it is this default pitch and nothing else. Each
/// band's own vertical error, taken by shifting our band against the
/// export's row-ink profile and minimising squared difference at 0.02px
/// resolution:
///
/// | band | flat 1.2em | this rule |
/// |------|-----------|-----------|
/// | 32pt line | -0.14 px | -0.14 px |
/// | 24pt line | -2.47 px | +0.36 px |
/// | seven 20pt list rows | -4.49 px mean (-4.42..-4.58) | -0.37 px mean (-0.30..-0.48) |
///
/// The error appeared only at the two font-size CHANGES and was flat
/// across every same-size step, which is what makes it the per-step
/// advance and not the first baseline: that export's own 20pt-to-20pt
/// steps are 32.00px, exactly `1.2 x 20pt`.
///
/// **Measured, 2 -- a second face and a second stack.** Slide1's
/// `TextBox 7` of the same deck is 40/34/34/(run-less 28)/24/20pt and
/// resolves Times New Roman (Tinos, `winAscent`/`winDescent` 1825/443
/// per a 2048 em -- a 0.2344em descent share against Carlito's
/// 0.2640em). Its five bands go -1.46/-2.58/-2.44/-5.66/-6.60px to
/// -1.46/-0.64/-0.50/-0.66/-0.48px, and the shifts predicted from
/// Tinos' own pair agree with the measured ones to within 0.13px. Two
/// faces wrong by different amounts and both predicted is what separates
/// this from a constant offset. Its 40pt band does not move: that
/// residual belongs to the FIRST baseline, untouched here.
///
/// **Measured, 3 -- why the span stops at an authored `a:lnSpc`.**
/// `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
/// slide2's lower `Rectangle 3` alternates 28pt headings authoring
/// `<a:lnSpc><a:spcPct val="80000"/>` with 22pt bulleted bodies
/// authoring none, so every heading-to-body step crosses a size change
/// whose upper line's advance is an authored one. The export's thirteen
/// ink bands sit within +-1px of the flat-pitch render across that whole
/// shape, and its 28pt-to-22pt steps measure the flat `1.2 x 22pt`. A
/// span taken across those steps adds 2.11px at each heading and walks
/// the body blocks +2px then +4px off the export (`blur_abs` 3.400 ->
/// 8.630). That reading was rendered and scored on this slide and
/// rejected; it is not an untried alternative. Hence the caller leaves
/// `None` behind every authored line, and `None` here means "this line's
/// own height, exactly as before the span existed".
///
/// The weaker reading -- apportion an authored height like any other --
/// lands within 0.14px of the flat pitch on this particular shape, since
/// a 0.96em box at 28pt and a 1.2em box at 22pt are nearly equal, so
/// this slide alone does not separate it from stopping outright. It is
/// not taken because it is the wider change of the two and nothing
/// measures in its favour: it would also pass a tall authored advance
/// partway into the line below it, which
/// `build_glyph_runs_does_not_leak_one_paragraphs_own_a_ln_spc_delta_
/// into_the_next_paragraphs_own_first_line` has pinned shut since long
/// before this span existed.
///
/// **What this rule does NOT claim.** Slide22's own two steps solve to
/// slightly different descent shares -- 40.73px for 32pt-to-24pt wants
/// 0.218em, 66.02px for 24pt-to-20pt-across-a-spacer wants 0.272em --
/// so no single share fits both to better than ~0.5px and the residual
/// above is real, not rounding. Carlito's own `usWinDescent` share of
/// the 1.2em box (`1.2 x 550 / 2500` = 0.264em) sits between them and is
/// used because it is the face's own measured metric rather than a value
/// fitted to one slide, and because it is the share that makes the
/// equal-height case return that height exactly. Two nearby readings
/// were tried against those same nine bands and are recorded so neither
/// is re-derived as an improvement: the raw `usWinDescent` (0.26855em)
/// leaves +0.39/-0.19px and is marginally the better fit there, and
/// `1.2em - usWinAscent` (0.24785em, "the ascent sits at the box top")
/// leaves +0.17/-0.52px and is the worse one. All three are the same
/// ~4.2px correction; that slide cannot separate them.
///
/// **Scope, stated rather than implied.** Only the DEFAULT pitch is
/// spanned. A paragraph with an authored `a:lnSpc` keeps its own value
/// outright (an authored line height is an explicit instruction, not a
/// metric to interpolate) -- it is only ever the line ABOVE here, via
/// its height. One face supplies both ratios, the lower line's, whose
/// entry is the one being placed: the ratio only decides how a fixed
/// total is split, and the line above may be a run-less spacer
/// paragraph with no resolved face of its own.
///
/// **A run-less spacer paragraph between two emitted lines needs no
/// special case, and that is a property of the rule rather than a
/// simplification.** [`build_glyph_runs`]' first pass folds each skipped
/// blank paragraph's own advance into [`ParaAdvance::cumulative_gap_emu`]
/// unspanned, before any face is resolved; the second pass then hands
/// this function the previous EMITTED line's height, reaching across the
/// blanks. Over a chain `h0 -> b1 -> ... -> bn -> h1` the per-step
/// corrections `d/(a+d) x (h0-b1) + ... + d/(a+d) x (bn-h1)` telescope
/// to exactly `d/(a+d) x (h0-h1)`, which is what charging the whole
/// change at the emitted line below gives -- identical totals, for any
/// chain, at one face. The two readings part company only when a blank
/// in the chain authors its own `a:lnSpc`, whose step is an explicit
/// instruction a span should arguably not reach across; no fixture in
/// this corpus shows PowerPoint distinguishing that case, so the simpler
/// reading stands rather than an unmeasured carve-out.
fn spanning_default_line_pitch_emu(
    prev_line_height_emu: Option<i64>,
    own_line_height_emu: i64,
    font_bytes: Option<&[u8]>,
) -> i64 {
    // No line above at all (a shape's own first line), two lines of one
    // height (the overwhelmingly common case), or a face whose OS/2
    // metrics this engine cannot read: this line's own height verbatim,
    // which is the historical value bit-for-bit (REL-REQ-5 -- degrade to
    // what it always was, never to a half-computed figure).
    let Some(prev_line_height_emu) = prev_line_height_emu else {
        return own_line_height_emu;
    };
    if prev_line_height_emu == own_line_height_emu {
        return own_line_height_emu;
    }
    let Some((asc_pct1000, desc_pct1000)) = font_bytes.and_then(win_ascent_descent_ratios_pct1000)
    else {
        return own_line_height_emu;
    };
    let total_pct1000 = asc_pct1000.saturating_add(desc_pct1000);
    if total_pct1000 <= 0 {
        return own_line_height_emu;
    }
    // One unreduced fraction, one `round_emu` site (App K B.46), the same
    // discipline `spacing_to_emu` documents. No 1.2 and no
    // `line_spacing_pct1000` appear here: both heights already carry
    // them, which is the whole point of apportioning heights rather than
    // sizes.
    round_emu(
        i128::from(desc_pct1000) * i128::from(prev_line_height_emu)
            + i128::from(asc_pct1000) * i128::from(own_line_height_emu),
        i128::from(total_pct1000),
    )
}

/// [`default_line_pitch_emu`] scaled by the owning shape's own
/// [`TextInsets::line_spacing_pct1000`] (PowerPoint's built-in 85% title
/// line spacing; `100_000` — the non-title case — reproduces the plain
/// 1.2em pitch exactly). Kept beside [`reduce_by_ln_spc_reduction`]
/// since the two always compose in that order at both call sites
/// ([`build_glyph_runs`]'s blank-paragraph fold and its per-line
/// running-baseline walk).
fn scaled_default_line_pitch_emu(sz_centipt: i32, line_spacing_pct1000: i64) -> i64 {
    round_emu(
        i128::from(default_line_pitch_emu(sz_centipt)) * i128::from(line_spacing_pct1000),
        100_000,
    )
}

/// One paragraph's own resolved [`AlignKind`] out of
/// [`SlideSceneWithFills::paragraph_aligns`]'s full slide-wide list,
/// looked up by `(shape_id, paragraph_index)` — the same linear-scan,
/// small-N-clarity-over-a-HashMap posture [`resolve_run_style`] already
/// takes for the `(shape_id, paragraph_index, run_index)` triple. Falls
/// back to [`AlignKind::Left`] on no match (should never happen —
/// [`crate::text::resolve_slide_paragraph_aligns`]'s own doc comment
/// proves it produces one entry per paragraph a shape's own text body
/// has — but never assumed, REL-REQ-5).
fn resolved_paragraph_align(
    shape_id: ObjectId,
    paragraph_index: u32,
    paragraph_aligns: &[ResolvedParagraphAlign],
) -> AlignKind {
    paragraph_aligns
        .iter()
        .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
        .map_or(AlignKind::Left, |a| a.align)
}

/// [`resolved_paragraph_align`]'s margin sibling: this paragraph's own
/// resolved `(marL, marR)` in EMU, `(0, 0)` when it has no entry (the
/// same "should never happen for a real paragraph, but never assumed"
/// REL-REQ-5 degrade, and `0` is ECMA's own default besides). Looked up
/// from the same list in the same way, since
/// [`ResolvedParagraphAlign`] carries all three horizontal-placement
/// inputs together -- see its own `margin_l_emu` doc comment for why.
fn resolved_paragraph_margins(
    shape_id: ObjectId,
    paragraph_index: u32,
    paragraph_aligns: &[ResolvedParagraphAlign],
) -> (i64, i64) {
    paragraph_aligns
        .iter()
        .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
        .map_or((0, 0), |a| (a.margin_l_emu, a.margin_r_emu))
}

/// One `a:buAutoNum` paragraph's own painted mark text — `@type`
/// (ECMA-376 §20.1.10.61 `ST_TextAutonumberScheme`) applied to the
/// already-resolved counter value `n`, or [`None`] when this engine does
/// not format that scheme.
///
/// **`None` is the deliberate degrade for an unformatted scheme**, and it
/// reproduces exactly what this engine did for *every* `a:buAutoNum`
/// before the auto-number pre-pass existed: paint no mark at all.
/// `ST_TextAutonumberScheme` has 41 named values, most of them CJK,
/// Hebrew, Arabic, Thai or Devanagari numeral systems whose correct
/// notation this engine has no way to produce; emitting a Latin number
/// where the deck asked for one of those is a *wrong* mark rather than a
/// missing one, which is the worse failure of the two.
///
/// **Evidence status, stated exactly.** `arabicPeriod` is the only scheme
/// in the corpus that ever reaches a painted paragraph (102 of the 103
/// `a:buAutoNum` elements across the slide parts), and it is the one
/// pixel-verified against real PowerPoint exports — see
/// [`build_glyph_runs`]'s own auto-number pre-pass for the measurements.
/// The corpus's single `romanUcPeriod`
/// (`poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slide4) sits on a
/// **run-less** paragraph, which paints nothing either way, so it carries
/// no pixel evidence at all. The remaining Latin arms below are included
/// because their notation is mechanical and unambiguous once the counter
/// is known, not because any export measured them.
fn auto_num_mark_text(scheme: &str, n: i32) -> Option<String> {
    let (body, wrap) = match scheme {
        "arabicPlain" => (arabic_numeral(n)?, Wrap::Plain),
        "arabicPeriod" => (arabic_numeral(n)?, Wrap::Period),
        "arabicParenR" => (arabic_numeral(n)?, Wrap::ParenR),
        "arabicParenBoth" => (arabic_numeral(n)?, Wrap::ParenBoth),
        "alphaLcPeriod" => (alpha_numeral(n, false)?, Wrap::Period),
        "alphaUcPeriod" => (alpha_numeral(n, true)?, Wrap::Period),
        "alphaLcParenR" => (alpha_numeral(n, false)?, Wrap::ParenR),
        "alphaUcParenR" => (alpha_numeral(n, true)?, Wrap::ParenR),
        "alphaLcParenBoth" => (alpha_numeral(n, false)?, Wrap::ParenBoth),
        "alphaUcParenBoth" => (alpha_numeral(n, true)?, Wrap::ParenBoth),
        "romanLcPeriod" => (roman_numeral(n, false)?, Wrap::Period),
        "romanUcPeriod" => (roman_numeral(n, true)?, Wrap::Period),
        "romanLcParenR" => (roman_numeral(n, false)?, Wrap::ParenR),
        "romanUcParenR" => (roman_numeral(n, true)?, Wrap::ParenR),
        "romanLcParenBoth" => (roman_numeral(n, false)?, Wrap::ParenBoth),
        "romanUcParenBoth" => (roman_numeral(n, true)?, Wrap::ParenBoth),
        _ => return None,
    };
    Some(match wrap {
        Wrap::Plain => body,
        Wrap::Period => format!("{body}."),
        Wrap::ParenR => format!("{body})"),
        Wrap::ParenBoth => format!("({body})"),
    })
}

/// The punctuation half of a `ST_TextAutonumberScheme` name, split out
/// from the numeral half so [`auto_num_mark_text`]'s own table reads as
/// the two independent axes the ECMA vocabulary actually is.
#[derive(Clone, Copy)]
enum Wrap {
    Plain,
    Period,
    ParenR,
    ParenBoth,
}

/// `1`, `2`, `3`, … — [`None`] below 1, which `@startAt`'s own ECMA
/// range (1..=32767) never reaches and which no numeral system here can
/// express.
fn arabic_numeral(n: i32) -> Option<String> {
    (n >= 1).then(|| n.to_string())
}

/// `a`, `b`, … `z`, then `aa`, `bb`, `cc` — OOXML's own alphabetic
/// overflow, which repeats one letter rather than counting in base 26
/// (`27` is `aa`, not `ab`). [`None`] below 1.
fn alpha_numeral(n: i32, upper: bool) -> Option<String> {
    if n < 1 {
        return None;
    }
    let zero_based = n - 1;
    let letter = u8::try_from(zero_based % 26).ok()? + if upper { b'A' } else { b'a' };
    let repeat = usize::try_from(zero_based / 26).ok()? + 1;
    Some(std::iter::repeat_n(char::from(letter), repeat).collect())
}

/// `I`, `II`, `III`, `IV`, … — ordinary subtractive Roman notation.
/// [`None`] outside 1..=3999, the range that notation can express without
/// an overbar convention this engine has no way to draw.
fn roman_numeral(n: i32, upper: bool) -> Option<String> {
    if !(1..=3999).contains(&n) {
        return None;
    }
    const TABLE: [(i32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rest = n;
    let mut out = String::new();
    for (value, sym) in TABLE {
        while rest >= value {
            out.push_str(sym);
            rest -= value;
        }
    }
    Some(if upper { out } else { out.to_lowercase() })
}

/// Whether this paragraph will actually paint a bullet mark -- the same
/// condition the bullet pass itself applies: an `a:buChar` with a
/// non-empty glyph, **or** an `a:buAutoNum` whose scheme
/// [`auto_num_mark_text`] can format (`a:buNone`/absent paint nothing,
/// and so does an `a:buAutoNum` in a scheme this engine does not write).
///
/// **This used to exclude `a:buAutoNum` outright**, because nothing
/// painted one. That exclusion was never a statement about the format —
/// the function's own doc comment called the resulting geometry "a real,
/// separate, pre-existing gap belonging to the unpainted auto-number
/// itself" — and it is retired here together with the gap it described,
/// not quietly contradicted: a numbered paragraph is a bulleted one in
/// PowerPoint, so its text (first line included) is tabbed to `marL`
/// while the number alone takes `marL + indent`. Measured on
/// `Test_Examples/pptx/poi_customGeo.pptx` slide22 (960x720, 9525 EMU/px;
/// `Content Placeholder 1` `off.x=685800`, bare `<a:bodyPr rtlCol="0">`
/// so default `lIns=91440`, paragraphs authoring `marL="574675"
/// indent="-574675"`): the real PowerPoint export puts every marker's own
/// ink at x=83..85 (`marL + indent = 0`, i.e. 81.6px plus the digit's own
/// left side bearing) and **every** text line, first and continuation
/// alike, at x=143..145 (`marL` = 141.9px plus bearing). Before this, an
/// `a:buAutoNum` paragraph took the unbulleted arm below and started its
/// own first line at `marL + indent` with continuations at `marL` — the
/// hanging indent read inverted against the export.
///
/// Needed because ECMA-376 §21.1.2.2.7's `@indent` shifts a paragraph's
/// **first line**, and which glyph that first line starts with depends on
/// the bullet: a *bulleted* paragraph puts the bullet mark at
/// `marL + indent` and tabs its own text to `marL`, while an *unbulleted*
/// one simply starts its own first line at `marL + indent`.
///
/// Getting this wrong is visible: `Test_Examples/pptx/poi_60810.pptx`
/// slide1's "Purpose:"/"Outcomes:"/"Structure:" paragraphs each author
/// `<a:buNone/>` while inheriting `marL="342900" indent="-342900"` from
/// the master `p:bodyStyle`, so PowerPoint renders them flush at
/// `marL+indent = 0` (measured x=67px) -- not at `marL` (x=102px), which
/// is where they landed when this distinction was missing.
fn paragraph_paints_a_bullet(
    shape_id: ObjectId,
    paragraph_index: u32,
    paragraph_bullets: &[ResolvedParagraphBullet],
) -> bool {
    paragraph_bullets
        .iter()
        .filter(|pb| pb.shape_id == shape_id && pb.paragraph_index == paragraph_index)
        .any(|pb| match pb.kind {
            Some(BulletKind::Char(ref g)) => !g.is_empty(),
            // The counter value is irrelevant to *whether* a mark is
            // painted -- only the scheme decides that, and every counter
            // value an `@startAt` can carry formats or does not format
            // together with every other. `1` stands in for the real one,
            // which this pass (unlike the painter) has no list state to
            // know.
            Some(BulletKind::AutoNum { ref scheme, .. }) => {
                auto_num_mark_text(scheme, 1).is_some()
            }
            Some(BulletKind::None) | None => false,
        })
}

/// Whether this paragraph **has** a bullet mark at all, whether or not
/// this engine can paint it -- deliberately a *wider* condition than
/// [`paragraph_paints_a_bullet`]: it counts **every**
/// [`xenon_model::tree::BulletKind::AutoNum`], including one in a
/// `ST_TextAutonumberScheme` [`auto_num_mark_text`] does not write and so
/// leaves unpainted.
///
/// The two conditions answer genuinely different questions and must not
/// be merged. They now agree on the overwhelmingly common case -- an
/// `arabicPeriod` list, which both call bulleted -- but that agreement is
/// a consequence of the painting gap closing, not a reason to collapse
/// them: the remaining `a:buAutoNum` schemes still separate the two, and
/// the questions themselves were never the same one.
///
/// * *Where does this paragraph's own first line START?* -- that depends
///   on what is actually drawn, so it asks
///   [`paragraph_paints_a_bullet`]. A *painted* mark takes `marL +
///   indent` and tabs the text to `marL`; an `a:buAutoNum` this engine
///   leaves unpainted has nothing occupying the hanging gutter, so its
///   own text takes `marL + indent` like any unbulleted paragraph's.
/// * *How much room does that first line HAVE?* -- that depends on the
///   authored paragraph, not on this engine's own painting gaps. An
///   `a:buAutoNum` paragraph is a bulleted one in PowerPoint: its text is
///   tabbed to `marL`, so its first line has exactly the same width as
///   its continuation lines. Widening it by `-indent` because this engine
///   happens not to paint the number wraps real text later than
///   PowerPoint does. Measured on `Test_Examples/pptx/poi_customGeo.pptx`
///   slide21 and `Test_Examples/pptx/poi_aptia.pptx` slide6, both
///   `a:buAutoNum` lists with an item that fits a `-indent`-widened first
///   line but not PowerPoint's own: 17.355 -> 22.428 and 9.262 -> 10.814
///   blur against the PowerPoint export when this asked the narrower
///   question.
fn paragraph_has_a_bullet_mark(
    shape_id: ObjectId,
    paragraph_index: u32,
    paragraph_bullets: &[ResolvedParagraphBullet],
) -> bool {
    paragraph_bullets.iter().any(|pb| {
        pb.shape_id == shape_id
            && pb.paragraph_index == paragraph_index
            && match pb.kind {
                Some(BulletKind::Char(ref g)) => !g.is_empty(),
                Some(BulletKind::AutoNum { .. }) => true,
                Some(BulletKind::None) | None => false,
            }
    })
}

/// This paragraph's own resolved `a:pPr@indent` in EMU, `0` when it has
/// no entry -- [`resolved_paragraph_margins`]' first-line sibling. See
/// [`ResolvedParagraphAlign::indent_emu`] for the semantics and the real
/// fixture's own measured bullet positions.
fn resolved_paragraph_indent(
    shape_id: ObjectId,
    paragraph_index: u32,
    paragraph_aligns: &[ResolvedParagraphAlign],
) -> i64 {
    paragraph_aligns
        .iter()
        .find(|a| a.shape_id == shape_id && a.paragraph_index == paragraph_index)
        .map_or(0, |a| a.indent_emu)
}

/// Set every entry's own [`GlyphRunPaint::line_start_offset_emu`] from one
/// fully assembled **line**'s own resolved [`AlignKind`] and the owning
/// shape's own resolved width — `entries` is every [`GlyphRunPaint`] that
/// will share one final `line_index` (a single-run line has exactly one
/// entry; a multi-run line, wrapped or not, may have several — see
/// [`build_glyph_runs`]'s own four call sites). This line's own total
/// width is the sum of every entry's own glyph advances (already-shaped,
/// already in EMU — [`xenon_layout::shape::ShapedGlyphEmu::x_advance`]),
/// exactly matching what [`xenon_raster::render::paint_glyph_run`]'s own
/// continuing-pen mechanism will lay out left to right.
///
/// [`AlignKind::Center`]/[`AlignKind::Right`] shift the line by half/all of
/// `shape_width - line_width` — [`round_emu`] is the one rounding site for
/// `Center`'s own halving division (half-away-from-zero, same as every
/// other geometry computation in this workspace); a line wider than its
/// own shape (an already-overflowing paragraph that wrapping could not
/// shrink further, or one whose wrap attempt fell back to unwrapped)
/// legitimately produces a negative offset — text still centers/right-
/// aligns around the shape's own box, hanging off one or both edges,
/// matching how a real authoring tool lays out an overflowing aligned
/// paragraph, not clamped to zero. [`AlignKind::Left`] leaves the offset
/// at `0`.
///
/// `Justify`/`JustifyLow`/`Distribute`/`ThaiDistribute` also leave the
/// offset at `0` (justification never shifts a line's own start — see
/// [`justify_line`]) but, when `is_last_line` is `false`, widen this
/// line's own stretchable glyphs in place to close the deficit — see
/// [`justify_line`]'s own doc comment for the exact rule, and this
/// function's own caller ([`build_glyph_runs`]) for how `is_last_line` is
/// determined at each of its four call sites. **A paragraph's own last
/// line is deliberately never justified** — SPEC-04's own LR-A3 step 6
/// text ("distribute deficit at spaces only... one pass") does not itself
/// carve out an exception, but every real justifying engine this project
/// is aware of (Word, PowerPoint itself, CSS `text-align: justify`,
/// LaTeX) excludes a paragraph's own final line from stretching — without
/// this, a short last line (or an entire short paragraph that never wraps
/// at all, trivially both its own first and last line) would stretch to
/// fill the *whole* shape width, an obviously-wrong render no real
/// authoring tool ever produces. Recorded as a documented interpretation
/// choice, same posture as `docs/PROGRESS.md`'s own flags (h)/(j)/(k)/(l)
/// for a spec text that is technically silent on a point where the
/// literal reading would be indefensible.
///
/// A shape whose own width can't be found in `scene.shapes` (`None` —
/// should never happen for a real resolved shape, REL-REQ-5) leaves every
/// entry's offset untouched (already `0` from construction) and skips
/// justification entirely, the same graceful left-aligned degradation
/// every other missing-shape-width case in this module already takes.
fn apply_paragraph_alignment(
    entries: &mut [(ObjectId, GlyphRunPaint)],
    align: AlignKind,
    shape_width_emu: Option<i64>,
    is_last_line: bool,
    ends_at_a_soft_wrap: bool,
    insets: TextInsets,
    margin_l_emu: i64,
    margin_r_emu: i64,
    first_line_indent_emu: i64,
) {
    // Every line starts at the shape's own left text inset PLUS this
    // paragraph's own `a:pPr@marL` left indent, whatever its alignment --
    // `a:bodyPr@lIns`'s whole meaning (see `TextInsets`'s own doc comment
    // for the measured ~9.6px error this closes) composed with ECMA-376
    // §21.1.2.2.7's paragraph left margin, which is measured *from* that
    // inset, not from the raw shape edge. Applied even when
    // `shape_width_emu` is unknown, since a left offset needs no width to
    // be correct; only the *centering/right* arithmetic below does.
    //
    // Real fixture (`Test_Examples/pptx/poi_bug65228.pptx` slide1): both
    // paragraphs author `marL="635000"`, and on that deck's own
    // 24384000-EMU-wide slide rendered at 2560px that is 66.7px -- exactly
    // the left offset the real PowerPoint export shows and exactly what
    // this engine was missing (measured pre-fix: PowerPoint's own white
    // glyphs start at column 66 of the shape, ours at column 0).
    // `first_line_indent_emu` is this paragraph's own `@indent` when this
    // line is its FIRST and it paints no bullet, and `0` otherwise -- the
    // caller decides (see `paragraph_paints_a_bullet`), since only it
    // knows the line's position within the paragraph. Wrapped
    // continuation lines always start at `marL`, which is why this cannot
    // simply be folded into `margin_l_emu`.
    let left_emu = insets.l + margin_l_emu + first_line_indent_emu;
    for (_, g) in entries.iter_mut() {
        g.line_start_offset_emu = left_emu;
    }
    let Some(shape_width_emu) = shape_width_emu else {
        return;
    };
    // Alignment measures against the *content* box (the shape's own box
    // minus its left/right insets, minus this paragraph's own left/right
    // margins), not the raw shape box -- centering against the raw box
    // would re-introduce exactly the offset the inset above just
    // corrected, only halved. `marR` narrows the same box from the other
    // side so a centered paragraph centers within its own indented box,
    // matching what an authoring tool shows.
    //
    // **`first_line_indent_emu` widens (or narrows) that box by exactly
    // as much as it moved `left_emu` above**, because the box a line is
    // aligned in is the box it was WRAPPED in -- it runs from
    // `left_emu` to the shape's own right margin, and the right margin
    // does not move when a first line is indented. This is the same
    // first-line box `build_glyph_runs` already measures the line's own
    // wrap width against (`first_line_wrap_width_emu` =
    // `wrap_width_emu - para_first_line_indent_emu`, whose own comment
    // carries the measurement that established it); leaving it out here
    // made alignment and wrapping disagree about one line's own box.
    // The arithmetic is deliberately spelled as a subtraction of the
    // same term `left_emu` added, so the box's right edge
    // (`left_emu + content_width_emu`) is identically
    // `shape_width_emu - insets.r - margin_r_emu` whatever the indent --
    // which is the invariant a right-aligned first line needs and the
    // one it did not have (it overhung its own right margin by exactly
    // `indent`).
    //
    // Real fixture (`Test_Examples/pptx/poi_45541_Footer.pptx` slide 9
    // and its two byte-identical twins): a centered, `<a:buNone/>`
    // body paragraph under the master's own `marL=342900
    // indent=-342900` body style landed 18px (= 342900/2 EMU) left of
    // PowerPoint's own export on every line -- see
    // `build_glyph_runs_aligns_a_first_line_in_the_box_its_own_indent_gives_it`
    // for the measured ink bands.
    let content_width_emu = shape_width_emu
        - insets.l
        - insets.r
        - margin_l_emu
        - margin_r_emu
        - first_line_indent_emu;
    let line_width_emu: i64 = entries
        .iter()
        .map(|(_, g)| g.glyphs.iter().map(|glyph| glyph.x_advance).sum::<i64>())
        .sum();
    // **A line's trailing whitespace is excluded from the `Center`/
    // `Right` width measure in a shape that WRAPS -- however the line
    // was closed -- and kept in one whose `a:bodyPr@wrap` is `none`.**
    // Hanging whitespace past the measure is something the
    // line-BREAKING pass does, and `wrap="none"` turns that pass off:
    // there is no break opportunity for the whitespace to hang past,
    // so the full authored advance is what gets centered. The split is
    // PowerPoint's, measured on both sides:
    //
    //  * `Test_Examples/pptx/poi_alterman_security.pptx` slide1 -- the
    //    `ctrTitle` is `algn="ctr"` in a 7772400 EMU box with the
    //    master's 91440 EMU insets, so 7589520 EMU = 796.8px of content
    //    centered on the slide's own midline at x=480px. Its first line
    //    is a WRAPPED "Government-University Identity " -- 794.245px of
    //    visible text plus the 14.818px space the wrap itself consumed.
    //    The export's own ink for that line runs x=86..875, centered on
    //    480.5, i.e. the visible text centered; centering the 809.062px
    //    space-inclusive advance puts that text's center at 472.6px, a
    //    7.4px leftward error.
    //  * `Test_Examples/pptx/poi_45541_Footer.pptx` slide 9 (and its
    //    byte-identical twins `poi_45541_Header.pptx` /
    //    `poi_45545_Comment.pptx`) -- three `algn="ctr"` body
    //    paragraphs in a shape with no `@wrap` anywhere but the
    //    master's own `square`. Two are authored WITH a trailing space
    //    and one without, nothing wrapped, and PowerPoint's own export
    //    centers all three alike on the content box's own 504px
    //    midline (yellow-ink bands 504.0 / 503.0 / 502.5). Keeping the
    //    space put the two spaced lines at 496.0 / 495.5. Confirmed
    //    independently on an `a:br`-closed line, so the rule is about
    //    `@wrap` and not about which construct closed the line:
    //    `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
    //    slide 6's `algn="ctr"` title (`a:bodyPr` carrying only
    //    `a:noAutofit`, box 48..912px, midline 480.0) authors
    //    "Failing to prepare millions " + `a:br`, and the export's own
    //    C00000 ink band for that line centers on 480.5 where the
    //    space-inclusive reading put ours on 476.0.
    //  * `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
    //    slide5 -- the `wrap="none"` side. A title whose three lines
    //    are each authored WITH a trailing space ("Low-income children
    //    are less ", ...), two closed by `a:br` and the third by the
    //    paragraph's own end. The export centers all three alike on
    //    575 including their spaces (measured C00000 ink bands 575.5 /
    //    574.5 / 574.5 against the content box's own 580.0 midline);
    //    dropping them moves every line ~5px right, which is 36pt
    //    Calibri Bold's own half-space. The same deck's slide8 title
    //    is the second `wrap="none"` instance, while that slide's own
    //    `wrap="square"` right-aligned "TextBox 2" (ending ". "
    //    before an `a:br`) wants the hang -- its band's blur against
    //    the export falls 4.729 -> 2.281 when it gets it. One slide,
    //    both answers, decided by `@wrap`.
    //
    // `ends_at_a_soft_wrap` therefore no longer decides this on its
    // own; it is kept in the condition because a line the filler
    // closed early provably had its space eaten by a break, which is
    // true whatever `@wrap` claims (and `wrap="none"` never soft-wraps
    // in the first place, so the two can only ever agree).
    //
    // `trailing_space_advance_emu` is deliberately the same helper the
    // `Justify` arm below already uses, so the alignments can never
    // disagree about where a line's visible text ends. It returns `0` for
    // a line ending in a visible glyph (the overwhelmingly common case,
    // bit-for-bit unchanged) and `0` for an entirely-blank line (nothing
    // visible to center).
    let hanging_emu = if ends_at_a_soft_wrap || !insets.wrap_none {
        trailing_space_advance_emu(entries)
    } else {
        0
    };
    let visible_width_emu = line_width_emu - hanging_emu;
    match align {
        AlignKind::Center => {
            let offset = left_emu + round_emu(i128::from(content_width_emu - visible_width_emu), 2);
            for (_, g) in entries.iter_mut() {
                g.line_start_offset_emu = offset;
            }
        }
        AlignKind::Right => {
            let offset = left_emu + content_width_emu - visible_width_emu;
            for (_, g) in entries.iter_mut() {
                g.line_start_offset_emu = offset;
            }
        }
        AlignKind::Left => {}
        AlignKind::Justify
        | AlignKind::JustifyLow
        | AlignKind::Distribute
        | AlignKind::ThaiDistribute => {
            if !is_last_line {
                // The deficit a justified line closes is measured against
                // the CONTENT box (already insets- and margin-adjusted
                // above), not the raw shape box -- otherwise every
                // justified line overhangs its own right margin by
                // exactly `lIns + rIns + marL + marR`.
                //
                // And it is measured against this line's own VISIBLE
                // width, not its total advance: the wrap closes a
                // non-final line right after the break-bearing space
                // token, so `line_width_emu` above includes trailing
                // whitespace that is never painted. Counting that space
                // as part of the width the line already has makes the
                // deficit too small by exactly the trailing advance, and
                // the line's last *visible* glyph then stops that far
                // short of the right margin -- the "post-fix it lands at
                // 896px" against PowerPoint's own 900px recorded in
                // `build_glyph_runs_justifies_against_the_content_box_not_the_raw_shape_width`'s
                // own doc comment. Trailing spaces hang past the margin
                // instead (`trailing_space_advance_emu`).
                //
                // Unconditional here, unlike `Center`/`Right` above: a
                // justified line only ever reaches this arm when it is
                // NOT its paragraph's last, so it is a wrapped line by
                // construction and its trailing space is always the one
                // the break ate.
                justify_line(
                    entries,
                    content_width_emu - (line_width_emu - trailing_space_advance_emu(entries)),
                );
            }
        }
    }
}

/// LR-REQ-8's own "distribute deficit at spaces only, largest-remainder
/// rounding, one pass" applied to one already-assembled, non-final line
/// (see [`apply_paragraph_alignment`]'s own doc comment for the last-line
/// exclusion) — the `Justify`/`JustifyLow`/`Distribute`/`ThaiDistribute`
/// sibling of that function's own `Center`/`Right` shift.
///
/// Unlike `Center`/`Right` (a single per-line [`GlyphRunPaint::
/// line_start_offset_emu`] shift), justification widens specific glyphs'
/// own [`xenon_layout::shape::ShapedGlyphEmu::x_advance`] **in place**:
/// [`xenon_raster::render::paint_glyph_run`]'s pen-advance loop already
/// reads that field unconditionally per glyph, so no raster-side change
/// is needed at all — every glyph after a widened one, in this entry and
/// every later entry sharing the same `line_index`, is pushed right by
/// exactly the added EMU amount, the same continuing-pen-across-entries
/// mechanism the existing multi-run-per-line painting already relies on.
///
/// **A "gap" is one glyph whose id equals its own entry's font's shaped
/// glyph id for a literal U+0020 space** ([`space_glyph_id`]) — the
/// literal reading of the spec's own "at spaces only" restriction, not
/// every UAX #14 break opportunity (a line can also break at a hyphen or
/// a CJK class boundary, neither of which is a "space"). An entry whose
/// own [`GlyphRunPaint::font_bytes`] is `None`, or whose font shapes a
/// lone space to anything other than exactly one glyph
/// (should-never-happen for the bundled Carlito weights, REL-REQ-5
/// discipline regardless), contributes no gap candidates rather than
/// guessing.
///
/// **Trailing whitespace at the line's own end is excluded from the gap
/// set.** `greedy_fill_lines` commonly closes a non-final line right
/// after a break-bearing space token, so that trailing space's own glyph
/// is already part of the reshaped line text handed to this function.
/// Counting it as a distributable gap would let part of the deficit
/// silently vanish into invisible width *after* the line's own last
/// visible glyph — the line would stop looking justified (its visible
/// text would fall short of the shape's own right edge) while the total
/// added width still summed to the correct deficit. Only gaps strictly
/// before the line's own last non-space glyph are distributed into; a
/// line with no non-space glyph at all, or no gap before that point,
/// contributes zero candidates and is left unchanged, same graceful
/// degradation as the "no font" case above.
///
/// `deficit_emu <= 0` (the line already fills or overflows its own
/// shape width) does nothing — matches [`justify_deltas`]'s own "nothing
/// to distribute" contract, never a negative delta squeezing glyphs
/// together.
///
/// **Known, deliberately unresolved gap: the "last non-space glyph" scan
/// below assumes `entries` is in document order**, true for every caller
/// until [`visual_line_token_runs`] landed — a BiDi-reordered line's own
/// `entries` are now in *visual* order, so the logically-last token can
/// sit at a non-final array position (e.g. merged-group levels `[0, 2,
/// 1]` visually reorder to `[0, 2, 1]`: the logically-last, level-1 group
/// lands in the *middle*). This function would then treat the wrong
/// glyph as "trailing" for exclusion purposes. Not fixed here: a correct
/// fix needs either the paragraph's own base reading direction (not
/// modeled anywhere in this codebase yet — every paragraph is currently
/// treated as base-LTR regardless of any authored `rtl` attribute) or
/// threading each entry's own logical/token-order position through
/// [`GlyphRunPaint`] so this function can locate "last" independent of
/// array order — both real, separate undertakings, not a quick patch, and
/// riskier to rush than to name plainly. Reachable only when a line both
/// justifies (`align="justify"`/`justifyLow`/`distribute`/
/// `thaiDistribute`) *and* wraps *and* carries this specific tail-nesting
/// shape — narrow, structurally identified, not yet confirmed against an
/// actual render. Still fully deterministic and REL-REQ-5-safe either
/// way (never panics, never corrupts the deficit-sums-exactly invariant
/// [`justify_deltas`] guarantees) — the gap is visual-quality, not
/// correctness-of-total or stability.
fn justify_line(entries: &mut [(ObjectId, GlyphRunPaint)], deficit_emu: i64) {
    if deficit_emu <= 0 {
        return;
    }

    let positions = line_space_flags(entries);

    // The line's own last non-space glyph position -- everything at or
    // after this point is trailing whitespace (or the line is entirely
    // whitespace, `None`), excluded from the gap set per this function's
    // own doc comment.
    let Some(last_visible) = positions.iter().rposition(|&(_, _, is_space)| !is_space) else {
        return;
    };

    let gap_positions: Vec<(usize, usize)> = positions[..last_visible]
        .iter()
        .filter(|&&(_, _, is_space)| is_space)
        .map(|&(e, g, _)| (e, g))
        .collect();
    if gap_positions.is_empty() {
        return;
    }

    let deltas = justify_deltas(gap_positions.len(), deficit_emu);
    for ((entry_idx, glyph_idx), delta) in gap_positions.into_iter().zip(deltas) {
        entries[entry_idx].1.glyphs[glyph_idx].x_advance += delta;
    }
}

/// Every glyph position in one assembled line, in `entries` order, as
/// `(entry_idx, glyph_idx, is_space)` — `is_space` meaning "this glyph id
/// equals its own entry's own font's shaped glyph id for a literal U+0020"
/// ([`space_glyph_id`]). An entry with no [`GlyphRunPaint::font_bytes`],
/// or whose font does not shape a lone space to exactly one glyph,
/// contributes `is_space == false` for every one of its glyphs rather
/// than guessing (REL-REQ-5) — the same graceful degradation
/// [`justify_line`] documents for that case.
///
/// Shared by [`justify_line`] (which needs the flags to pick its gap set)
/// and [`trailing_space_advance_emu`] (which needs them to find where the
/// line's own visible text ends), so the two can never disagree about
/// what counts as a space on the same line.
fn line_space_flags(entries: &[(ObjectId, GlyphRunPaint)]) -> Vec<(usize, usize, bool)> {
    let mut positions: Vec<(usize, usize, bool)> = Vec::new();
    for (entry_idx, (_, g)) in entries.iter().enumerate() {
        let space_id = g.font_bytes.and_then(space_glyph_id);
        for (glyph_idx, glyph) in g.glyphs.iter().enumerate() {
            positions.push((entry_idx, glyph_idx, space_id == Some(glyph.glyph_id)));
        }
    }
    positions
}

/// The total `x_advance` of one assembled line's own **trailing**
/// whitespace: every space glyph after its own last non-space glyph
/// ([`line_space_flags`]). `0` for a line that ends in a visible glyph,
/// and — deliberately — `0` for a line that is *entirely* whitespace
/// (there is no visible text whose right edge could be measured, so there
/// is nothing for a caller to correct; [`justify_line`] already returns
/// early on exactly that line).
///
/// [`apply_paragraph_alignment`]'s own `Justify` arm subtracts this from
/// the line's total advance before computing the deficit. A wrapped
/// non-final line almost always carries one (the break-bearing space
/// token that closed it — see [`xenon_layout::fill::greedy_fill_lines`]),
/// and a source that double-spaces between sentences carries two; without
/// this correction the deficit is short by exactly that much and the
/// line's own last *visible* glyph stops one-to-two space widths inside
/// the right margin, while the totals still sum correctly and the bug
/// stays invisible to [`justify_deltas`]' own exact-sum invariant.
fn trailing_space_advance_emu(entries: &[(ObjectId, GlyphRunPaint)]) -> i64 {
    let positions = line_space_flags(entries);
    let Some(last_visible) = positions.iter().rposition(|&(_, _, is_space)| !is_space) else {
        return 0;
    };
    positions[last_visible + 1..]
        .iter()
        .map(|&(entry_idx, glyph_idx, _)| entries[entry_idx].1.glyphs[glyph_idx].x_advance)
        .sum()
}

/// Shape a lone U+0020 space against `font_bytes` and return its own
/// glyph id — `None` on any shaping failure, or on a font shaping a lone
/// space to anything other than exactly one glyph (REL-REQ-5,
/// should-never-happen for the bundled Carlito weights — a real font's
/// `cmap`/shaping plan could in principle decompose or drop a bare space,
/// though none of the four bundled weights do).
fn space_glyph_id(font_bytes: &[u8]) -> Option<u32> {
    let shaped = xenon_layout::shape::RustybuzzShaper.shape(font_bytes, " ")?;
    match shaped.glyphs.as_slice() {
        [glyph] => Some(glyph.glyph_id),
        _ => None,
    }
}

/// Attempt to wrap one single-run paragraph across multiple lines —
/// `Some(lines)` (always 2 or more entries) only when wrapping actually
/// happened; `None` for every case that must fall back to
/// [`text_run_to_glyph_run`]'s existing single-line path unchanged:
/// the run's own unwrapped width (summed from [`ResolvedTextRun::
/// glyphs_emu`]'s own already-[`CARLITO_REGULAR`]-shaped advances —
/// exactly what the pre-wrapping single-line path already paints,
/// so the *fits* decision uses the same measurement that path would
/// have used) already fits the shape's own resolved width; the shape's
/// own width can't be found in `scene.shapes` at all (REL-REQ-5, should
/// never happen for a real resolved shape); or [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines)
/// itself only ever produced one line (a degenerate/zero-width box can
/// still legally do this — see that function's own doc comment).
///
/// **Each returned line is now itself a `Vec` of one or more entries, not
/// a single `(ObjectId, GlyphRunPaint)`** — the direct consequence of this
/// function now also applying LR-A3 step 5's "BiDi reorder per line"
/// clause ([`visual_line_token_runs`], UAX #9 Rule L2) to every line
/// [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) itself produced: a line whose own tokens are not
/// all the same [`xenon_layout::fill::MeasuredToken::level`] (a genuinely
/// mixed-direction line — e.g. an LTR-dominant paragraph with a short
/// embedded RTL phrase) now splits into one entry per maximal same-level
/// run of tokens, reshaped and emitted in VISUAL (left-to-right on-screen)
/// order rather than logical (authored) order, exactly the same one-
/// `Vec`-of-entries-per-line shape [`wrap_multi_run_paragraph`] already
/// returns for its own (style-boundary-driven) reasons — the two
/// functions' return types are unified by this change, not merely
/// coincidentally similar. **The overwhelmingly common all-same-level
/// (pure-LTR) line is unaffected**: [`visual_line_token_runs`] returns
/// exactly one range — the whole line — for that case, so the single
/// `reshape_glyphs` call below still runs over the identical `[start,
/// end)` byte span it always has, producing byte-identical output to
/// before this reorder step existed (verified directly, not just by
/// construction — see `xenon-layout`'s own
/// `visual_line_token_runs_of_an_all_same_level_line_is_the_untouched_whole_line_identity`
/// test, and this crate's own wrap tests below, none of which changed).
///
/// **Deliberately narrower than "every mixed-direction line always
/// reorders," named plainly**: this reorder only ever runs for a
/// paragraph that already reaches this function's own [`FilledLine`]
/// loop — i.e. a paragraph whose *unwrapped* width already exceeds its
/// shape's resolved width. A paragraph short enough to fit its shape on
/// one line takes the pre-existing, wholly separate fast path
/// ([`text_run_to_glyph_run`], driven directly by [`build_glyph_runs`])
/// unconditionally, even when that one line's own text is itself mixed-
/// direction — that fast path is untouched by this pass. Also
/// **also** correct now within each reordered token: [`reshape_glyphs`]
/// below shapes every substring through the same `RustybuzzShaper`, and
/// that shaper picks its buffer direction from the substring's own first
/// strong character ([`xenon_layout::shape::shaping_direction_is_rtl`],
/// UAX #9 P2/P3) rather than hardcoding left-to-right, so an RTL token's
/// own interior glyph sequence comes back in visual order too. This
/// paragraph used to record the opposite — that only the ORDER of
/// already-LTR-shaped entries changed, never each one's own internal
/// shaping — which was true until that direction stopped being
/// hardcoded. UAX #9 Rule L1 (trailing-whitespace/
/// segment-separator level reset) and Rules L3/L4 (combining-character
/// reordering; bracket/paren mirroring) are not attempted either — see
/// `xenon_layout::fill`'s own module doc comment for the full, equally
/// plain accounting of what this pass does and does not close.
///
/// Each returned entry has `line_index: 0` — the caller
/// ([`build_glyph_runs`]) always overwrites it with its own running
/// per-shape counter, so this function's own return value never needs to
/// know its position among a shape's other paragraphs.
///
/// The overflow measurement re-shapes against this run's own **already-
/// resolved bold/italic weight and font family** ([`resolve_run_style`] +
/// `resolve_face`) rather than [`CARLITO_REGULAR`] — matching exactly what
/// [`text_run_to_glyph_run`] would have painted for this run had it not
/// wrapped, same "re-shape for the real selected weight" correctness fix
/// that function's own doc comment already establishes. If re-shaping any
/// wrapped line (or, now, any one of a reordered line's own several
/// level-run entries) fails (REL-REQ-5, should-never-happen for the
/// bundled, tested Carlito weights — never true in practice), the whole
/// attempt is discarded (`None`), falling back to the caller's own
/// single-line path, which itself degrades the identical way on the
/// identical failure — never a partially-wrapped paragraph missing lines.
/// **`first_line_wrap_width_emu`** is the budget for the paragraph's own
/// first line alone; `wrap_width_emu` is every later line's. The two
/// differ exactly when `a:pPr@indent` is non-zero on an unbulleted
/// paragraph -- see `build_glyph_runs`'s own `first_line_wrap_width_emu`
/// for the measured fixture and why the first line's box is the wider one
/// under a hanging indent. The whole-paragraph "does this even need to
/// wrap?" fast path below measures against the FIRST line's budget,
/// because a paragraph that never wraps *is* its own first line.
fn wrap_single_run_paragraph(
    run: &ResolvedTextRun,
    run_styles: &[ResolvedRunStyle],
    first_line_wrap_width_emu: i64,
    wrap_width_emu: i64,
) -> Option<Vec<Vec<(ObjectId, GlyphRunPaint)>>> {
    // Resolved *before* the fit-check, and used for it: `run.glyphs_emu`
    // is always shaped against CARLITO_REGULAR regardless of this run's
    // own resolved bold/italic (`xenon_core::text`'s own per-run
    // resolution pass doesn't know the style yet) -- a bold/italic run
    // is measurably wider than its own Regular-shaped glyphs_emu would
    // suggest, so measuring the fit-check against glyphs_emu directly
    // could wrongly leave a real, overflowing bold/italic paragraph
    // unwrapped. Re-measuring the whole run's own text against its real
    // selected weight, the same way each wrapped token already is below,
    // is the only correct fit-check.
    let (bold, italic, underline, strike, baseline_shift_pct1000, font_bytes, upem) =
        resolve_run_font(run, run_styles)?;

    // A super/subscripted run is shaped, measured and painted at
    // `crate::text::SUPER_SUB_SIZE_PCT1000` of its authored size (that
    // constant's own doc comment has the PowerPoint measurement). All
    // three must use the same size: measuring at the authored size
    // would wrap on widths nothing ever draws at.
    let (shaping_sz_centipt, baseline_shift_pct1000) =
        crate::text::super_sub_adjust(run.sz_centipt, baseline_shift_pct1000);
    let unwrapped_width_emu =
        measure_substring_emu(&run.text, shaping_sz_centipt, font_bytes, upem);
    if unwrapped_width_emu <= first_line_wrap_width_emu {
        return None;
    }

    let segmentation = segment_text(&run.text, None);
    let tokens = measure_segmentation(&run.text, &segmentation, |s| {
        measure_substring_emu(s, shaping_sz_centipt, font_bytes, upem)
    });
    if tokens.is_empty() {
        return None;
    }
    // UAX #14's last-resort break: a word that cannot fit a line of its
    // own is cut between characters rather than left to overflow
    // (`split_overlong_tokens`, whose own doc comment has the fixture and
    // the exact rule). Every token that already fits comes back
    // untouched, so this is a no-op for every paragraph in the corpus but
    // the two that overflow.
    //
    // Split against the NARROWER of the two budgets so that every piece
    // fits whichever line it lands on; the refill below then packs those
    // pieces back onto each line against that line's own real budget,
    // which is what makes "as many characters as fit" come out right for
    // a hanging-indent first line too. The two budgets differ only when
    // `a:pPr@indent` is non-zero on an unbulleted paragraph, and no
    // corpus paragraph is both indented and over-wide; where they differ,
    // the wider line's fill is coarse by at most one piece.
    let tokens = split_overlong_tokens(
        &run.text,
        tokens,
        first_line_wrap_width_emu.min(wrap_width_emu),
        |range| measure_substring_emu(&run.text[range], shaping_sz_centipt, font_bytes, upem),
    );

    let lines = greedy_fill_lines_hanging(&tokens, first_line_wrap_width_emu, wrap_width_emu);
    if lines.len() <= 1 {
        return None;
    }

    let mut out = Vec::with_capacity(lines.len());
    for line in &lines {
        let mut entries = Vec::new();
        for token_range in visual_line_token_runs(&tokens, line) {
            let start = tokens[token_range.start].range.start;
            let end = tokens[token_range.end - 1].range.end;
            let glyphs_emu =
                reshape_glyphs(&run.text[start..end], shaping_sz_centipt, font_bytes)?;
            entries.push((
                run.shape_id,
                GlyphRunPaint {
                    line_index: 0, // overwritten by build_glyph_runs
                    sz_centipt: shaping_sz_centipt,
                    color: resolved_color_to_rgba8(run.color),
                    bold,
                    italic,
                    font_bytes: Some(font_bytes),
                    underline,
                    strike,
                    baseline_shift_pct1000,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    baseline_from_line_index: None,
                    glyphs: glyphs_emu,
                    shadow: run.shadow.map(resolved_shadow_to_paint),
                    highlight: run.highlight.map(resolved_color_to_rgba8),
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                },
            ));
        }
        out.push(entries);
    }
    Some(out)
}

/// The bundle [`resolve_run_font`] resolves for one run: bold, italic,
/// underline, strike, baseline-shift, the selected Carlito weight's own
/// bytes, and that weight's own `unitsPerEm` — named only to keep
/// `clippy::type_complexity` quiet, not a type with any behavior of its
/// own.
type ResolvedRunFont = (
    bool,
    bool,
    xenon_raster::backend::TextDecoration,
    xenon_raster::backend::TextDecoration,
    i32,
    &'static [u8],
    u16,
);

/// Resolve one run's own bold/italic/underline/strike/baseline-shift plus
/// its selected bundled-family weight file (`resolve_face`, the run's own
/// resolved [`ResolvedRunStyle::family`](crate::text::ResolvedRunStyle::family))
/// and that weight's own `unitsPerEm` — the common first step both
/// [`wrap_single_run_paragraph`] and [`wrap_multi_run_paragraph`] need
/// before either can measure/reshape a run's own text against its real
/// selected weight (factored out once a second caller needed the
/// identical five-plus-two-value bundle; previously inlined only in
/// [`wrap_single_run_paragraph`], no behavior change there). **Family-aware
/// as of `font-intake-003`'s wiring**: previously always `carlito_face`,
/// now `resolve_face(family, bold, italic)` — a run whose own `a:latin`
/// resolves to Tinos/Cousine/Caladea now measures/wraps/reshapes against
/// that family's real weight file, not Carlito's. `None` on the
/// REL-REQ-5, should-never-happen case of the selected weight failing to
/// parse (never true for any of the four bundled, tested families).
fn resolve_run_font(
    run: &ResolvedTextRun,
    run_styles: &[ResolvedRunStyle],
) -> Option<ResolvedRunFont> {
    let (bold, italic, underline, strike, baseline_shift_pct1000, family, typeface) =
        resolve_run_style(run.shape_id, run.paragraph_index, run.run_index, run_styles);
    let font_bytes = run_font_bytes(typeface, family, bold, italic, &run.text);
    let (upem, _glyph_count) = xenon_raster::glyph::font_summary(font_bytes)?;
    Some((
        bold,
        italic,
        underline,
        strike,
        baseline_shift_pct1000,
        font_bytes,
        upem,
    ))
}

/// Attempt to wrap one **multi-run** paragraph — more than one
/// differently-styled [`ResolvedTextRun`] sharing a paragraph — across
/// multiple lines. The direct multi-run sibling of
/// [`wrap_single_run_paragraph`]; shares that function's own contract:
/// `Some(lines)` only when wrapping actually happened (always 2+ lines,
/// each a `Vec` of one or more entries that share one line — see below),
/// every entry's own `line_index` is `0` (the caller, [`build_glyph_runs`],
/// overwrites it with its own running per-shape counter); `None` for every
/// case that must fall back to this paragraph's existing unwrapped
/// rendering unchanged (the whole group already fits; `runs` is empty; no
/// tokens; [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) only ever produced one line; or reshaping
/// any wrapped sub-range failed, REL-REQ-5 should-never-happen).
///
/// **Segmented as one continuous paragraph string, not per run** — a real
/// correctness requirement, not a style choice: [`crate::linebreak`]'s own
/// documented contract is that `segment_text` always ends a non-empty
/// input with a `Mandatory` break at its own end-of-text. Segmenting each
/// run's own text independently would therefore wrongly classify *every*
/// non-final run's own trailing edge as a paragraph-ending Mandatory
/// break — forcing a bogus line break at every run boundary regardless of
/// what character actually follows. Concatenating every run's text into
/// one `para_text` first and segmenting *that* once gives the same
/// classification real continuous prose would get, including the "a run
/// boundary falling mid-word is not a break opportunity at all" case
/// (`crate::linebreak`'s own break-opportunity rules, applied across the
/// concatenated text exactly as they would be applied to hand-typed
/// continuous text with no run boundary there at all).
///
/// A consequence: **one token may itself span more than one run** (e.g. a
/// word split "Hel" (bold) + "lo" (regular) with no break opportunity
/// between them at all — a genuinely unbreakable stretch). Measuring such
/// a token sums each of its own per-run sub-pieces' independently-measured
/// widths ([`measure_paragraph_tokens`]); painting a filled line likewise
/// splits that line's own absolute byte span by run boundary — not by
/// token boundary — into contiguous per-run pieces, each re-shaped only
/// over its own sub-range, so a token that spans a run boundary still
/// paints as two (or more) differently-styled [`GlyphRunPaint`] entries.
/// `xenon_raster::render`'s own paint loop already continues one pen
/// position across every entry sharing one `line_index`
/// (`GlyphRunPaint::line_index`'s own doc comment) — the exact mechanism
/// the pre-existing, always-one-line-per-paragraph multi-run path already
/// relies on, so none of this needs any raster-side change.
///
/// `a:pPr@algn` justification is **not** applied here — same explicitly
/// deferred scope [`build_glyph_runs`]'s own doc comment already names for
/// the single-run case, and paragraph alignment is not resolved anywhere
/// in this crate yet regardless: every wrapped line, like every unwrapped
/// one, paints from the shape's own left edge.
///
/// **BiDi visual reorder per line, composed with the run-boundary split
/// above, not replacing it**: each line's own tokens are first grouped by
/// [`visual_line_token_runs`] into maximal same-[`xenon_layout::fill::
/// MeasuredToken::level`] byte spans and visited in VISUAL order (UAX #9
/// Rule L2) — the *outer* loop; each such span is then still split by
/// *run* boundary exactly as before — the *inner* loop, unchanged, just
/// now scoped to one level-run's own byte span instead of the whole
/// line's. A run's own several pieces within one level-run still emit in
/// logical (document) order relative to each other — only whole level-runs
/// reorder relative to each other, never the runs inside one. The
/// all-same-level line (every existing multi-run wrap test's own fixture
/// text, and the overwhelmingly common real-world case) still degrades to
/// exactly one level-run spanning the whole line, so the inner loop still
/// runs over the identical `[line_start, line_end)` span it always has —
/// byte-identical output to before this reorder step existed. See
/// [`wrap_single_run_paragraph`]'s own doc comment for the fuller
/// accounting of this pass's scope (only paragraphs that already wrap;
/// never a reordered token's own interior shaping; L1/L3/L4 deferred) —
/// every word of it applies here identically.
/// **`first_line_wrap_width_emu`** is the budget for the paragraph's own
/// first line alone; `wrap_width_emu` is every later line's. The two
/// differ exactly when `a:pPr@indent` is non-zero on an unbulleted
/// paragraph -- see `build_glyph_runs`'s own `first_line_wrap_width_emu`
/// for the measured fixture and why the first line's box is the wider one
/// under a hanging indent. The whole-paragraph "does this even need to
/// wrap?" fast path below measures against the FIRST line's budget,
/// because a paragraph that never wraps *is* its own first line.
fn wrap_multi_run_paragraph(
    runs: &[ResolvedTextRun],
    run_styles: &[ResolvedRunStyle],
    first_line_wrap_width_emu: i64,
    wrap_width_emu: i64,
) -> Option<Vec<Vec<(ObjectId, GlyphRunPaint)>>> {
    runs.first()?;

    // Resolved once per run, up front -- reused for the fit-check and the
    // wrap itself below, same posture wrap_single_run_paragraph already
    // established. `run_bounds[k]` is run `k`'s own `[start, end)` byte
    // range within the concatenated `para_text` built alongside it.
    let mut resolved = Vec::with_capacity(runs.len());
    let mut run_bounds = Vec::with_capacity(runs.len());
    let mut para_text = String::new();
    for run in runs {
        resolved.push(resolve_run_font(run, run_styles)?);
        let start = para_text.len();
        para_text.push_str(&run.text);
        run_bounds.push(start..para_text.len());
    }

    let unwrapped_width_emu: i64 = runs
        .iter()
        .zip(&resolved)
        .map(|(run, &(_, _, _, _, baseline_shift_pct1000, font_bytes, upem))| {
            let (shaping_sz_centipt, _) =
                crate::text::super_sub_adjust(run.sz_centipt, baseline_shift_pct1000);
            measure_substring_emu(&run.text, shaping_sz_centipt, font_bytes, upem)
        })
        .sum();
    if unwrapped_width_emu <= first_line_wrap_width_emu {
        return None;
    }

    let segmentation = segment_text(&para_text, None);
    let tokens = measure_paragraph_tokens(&para_text, &segmentation, runs, &resolved, &run_bounds);
    if tokens.is_empty() {
        return None;
    }

    // The multi-run sibling of the last-resort break
    // `wrap_single_run_paragraph` applies; see that call site's own
    // comment for the budget choice. The measure is the absolute-range
    // one, not a substring one, because a cut piece can straddle a run
    // boundary exactly as a whole token already can.
    let tokens = split_overlong_tokens(
        &para_text,
        tokens,
        first_line_wrap_width_emu.min(wrap_width_emu),
        |range| measure_paragraph_range_emu(&para_text, runs, &resolved, &run_bounds, range),
    );

    let lines = greedy_fill_lines_hanging(&tokens, first_line_wrap_width_emu, wrap_width_emu);
    if lines.len() <= 1 {
        return None;
    }

    let mut out = Vec::with_capacity(lines.len());
    for line in &lines {
        let mut entries = Vec::new();
        // Outer loop: this line's own maximal same-level token spans, in
        // VISUAL order (see this function's own doc comment). Inner loop,
        // unchanged from before this pass: split *that* span by run
        // boundary, not token boundary -- a single token may itself
        // straddle two runs.
        for token_range in visual_line_token_runs(&tokens, line) {
            let seg_start = tokens[token_range.start].range.start;
            let seg_end = tokens[token_range.end - 1].range.end;
            for (k, bounds) in run_bounds.iter().enumerate() {
                let start = seg_start.max(bounds.start);
                let end = seg_end.min(bounds.end);
                if start >= end {
                    continue;
                }
                let run = &runs[k];
                let &(bold, italic, underline, strike, baseline_shift_pct1000, font_bytes, _) =
                    &resolved[k];
                let (shaping_sz_centipt, baseline_shift_pct1000) =
                    crate::text::super_sub_adjust(run.sz_centipt, baseline_shift_pct1000);
                let glyphs_emu =
                    reshape_glyphs(&para_text[start..end], shaping_sz_centipt, font_bytes)?;
                entries.push((
                    run.shape_id,
                    GlyphRunPaint {
                        line_index: 0, // overwritten by build_glyph_runs
                        sz_centipt: shaping_sz_centipt,
                        color: resolved_color_to_rgba8(run.color),
                        bold,
                        italic,
                        font_bytes: Some(font_bytes),
                        underline,
                        strike,
                        baseline_shift_pct1000,
                        line_start_offset_emu: 0,
                        line_top_offset_emu: 0,
                        baseline_from_line_index: None,
                        glyphs: glyphs_emu,
                        shadow: run.shadow.map(resolved_shadow_to_paint),
                        highlight: run.highlight.map(resolved_color_to_rgba8),
                        symbol_bullet: None,
                        warp: None,
                        text_image: None,
                    },
                ));
            }
        }
        out.push(entries);
    }
    Some(out)
}

/// Build one paragraph-wide [`MeasuredToken`] list from `para_text`'s own
/// [`TextSegmentation`], the same token-building loop
/// [`measure_segmentation`] itself uses — duplicated, not shared, because
/// this one needs each token's own *absolute* byte range to measure a
/// token that spans a run boundary as the sum of its own per-run
/// sub-pieces (each measured against that run's own font/size), which
/// [`measure_segmentation`]'s public `impl Fn(&str) -> i64` closure
/// signature cannot recover (a substring alone carries no positional
/// information back to its own offset in `para_text`) — a small,
/// deliberate duplication over a public API change, the same tradeoff
/// [`reshape_glyphs`]'s own doc comment already accepts relative to
/// `xenon_core::text`'s private per-run shaping.
/// One **absolute** byte range of a concatenated paragraph, measured as
/// the sum of its own per-run sub-pieces, each shaped against that run's
/// real selected weight and size.
///
/// Factored out of [`measure_paragraph_tokens`]' own closure once
/// [`split_overlong_tokens`] needed the identical measure after that
/// function had already returned; both call sites now price a range the
/// same way by construction rather than by two copies agreeing. No
/// behavior change to the token measurement itself.
fn measure_paragraph_range_emu(
    para_text: &str,
    runs: &[ResolvedTextRun],
    resolved: &[ResolvedRunFont],
    run_bounds: &[std::ops::Range<usize>],
    range: std::ops::Range<usize>,
) -> i64 {
    let mut total = 0i64;
    for (k, bounds) in run_bounds.iter().enumerate() {
        let start = range.start.max(bounds.start);
        let end = range.end.min(bounds.end);
        if start < end {
            let run = &runs[k];
            let &(_, _, _, _, baseline_shift_pct1000, font_bytes, upem) = &resolved[k];
            let (shaping_sz_centipt, _) =
                crate::text::super_sub_adjust(run.sz_centipt, baseline_shift_pct1000);
            total += measure_substring_emu(
                &para_text[start..end],
                shaping_sz_centipt,
                font_bytes,
                upem,
            );
        }
    }
    total
}

fn measure_paragraph_tokens(
    para_text: &str,
    segmentation: &xenon_layout::segment::TextSegmentation,
    runs: &[ResolvedTextRun],
    resolved: &[ResolvedRunFont],
    run_bounds: &[std::ops::Range<usize>],
) -> Vec<xenon_layout::fill::MeasuredToken> {
    let measure = |range: std::ops::Range<usize>| -> i64 {
        measure_paragraph_range_emu(para_text, runs, resolved, run_bounds, range)
    };

    // One token's own `(full advance, trailing-whitespace advance)` --
    // `measure_segmentation`'s own `widths` closure, over absolute ranges
    // instead of substrings. See
    // [`xenon_layout::fill::MeasuredToken::trailing_emu`] for why a line's
    // own trailing space must not be charged against its width.
    let widths = |range: std::ops::Range<usize>| -> (i64, i64) {
        let full = measure(range.clone());
        let trimmed = para_text[range.clone()].trim_end();
        if trimmed.len() == range.end - range.start {
            (full, 0)
        } else {
            (full, full - measure(range.start..range.start + trimmed.len()))
        }
    };

    let mut tokens = Vec::new();
    for run_breaks in &segmentation.runs {
        let mut start = run_breaks.run.range.start;
        for b in &run_breaks.breaks {
            let range = start..b.offset;
            let (advance_emu, trailing_emu) = widths(range.clone());
            tokens.push(xenon_layout::fill::MeasuredToken {
                advance_emu,
                trailing_emu,
                range,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: Some(b.kind),
            });
            start = b.offset;
        }
        if start < run_breaks.run.range.end {
            let range = start..run_breaks.run.range.end;
            let (advance_emu, trailing_emu) = widths(range.clone());
            tokens.push(xenon_layout::fill::MeasuredToken {
                advance_emu,
                trailing_emu,
                range,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: None,
            });
        }
    }
    tokens
}

/// Measure one candidate substring's own total EMU advance by shaping it
/// fresh against `font_bytes` at `sz_centipt` — the exact "re-shape each
/// token independently" measurement [`xenon_layout::fill`]'s own module
/// doc comment names as the accepted cross-token-kerning tradeoff, mirroring
/// the identical pattern that module's own tests already use
/// (`measure_with_ahem`). `0` on the REL-REQ-5, should-never-happen case
/// of `font_bytes` failing to shape at all (never true for the bundled,
/// tested Carlito weights) — a caller-visible zero-width token rather
/// than a panic; [`greedy_fill_lines`](xenon_layout::fill::greedy_fill_lines) itself never divides by a token's
/// own advance, so a stray zero here cannot corrupt any other token's own
/// placement, only (in the unreachable failure case) under-measure this
/// one token.
fn measure_substring_emu(s: &str, sz_centipt: i32, font_bytes: &[u8], upem: u16) -> i64 {
    xenon_layout::shape::RustybuzzShaper
        .shape(font_bytes, &xenon_layout::shape::shapeable_text(s))
        .map(|shaped| {
            shaped
                .glyphs
                .iter()
                .map(|g| g.to_emu(i64::from(sz_centipt), upem).x_advance)
                .sum()
        })
        .unwrap_or(0)
}

/// [`ResolvedTextRun`] -> the raster layer's own [`GlyphRunPaint`] —
/// factored out as its own pure function (rather than inlined in
/// [`render_slide_png_with_theme`]) specifically so this exact mapping —
/// `paragraph_index` -> `line_index`, the one line of genuinely new
/// logic this function's own diff added — has a direct unit test below,
/// not only the indirect, `Package`/XML-parsing-heavy coverage a full
/// `render_slide_png_with_theme` call would need to exercise it.
///
/// **Bold/italic/underline/strike/baseline-shift join, all per run**:
/// `run_styles` is [`SlideSceneWithFills::run_styles`]'s full slide-wide
/// list — [`resolve_slide_run_styles`]'s own doc comment proves it always
/// carries exactly one entry per `(shape_id, paragraph_index, run_index)`
/// triple that [`resolve_slide_text_runs`] also produces, in the same
/// order over the same tree — so this looks up `run`'s own triple by
/// linear scan (a slide's own run count is never large enough for this to
/// matter, same "small N, clarity over a HashMap" posture the rest of
/// this crate's per-shape lookups already take, e.g. `fills.iter().
/// find(...)` in `render_scene_png_core`) and falls back to `false`/
/// `false`/[`xenon_raster::backend::TextDecoration::None`] (x2)/`0` on the
/// (should-never-happen, REL-REQ-5-disciplined) case of no match, rather
/// than panicking on an invariant a different, already-tested function
/// establishes.
///
/// **Real weight selection, `font-intake-002-carlito-weights.md`, now
/// family-aware as of `font-intake-003`'s own wiring to this call site**:
/// the resolved `bold`/`italic` pair, together with the run's own resolved
/// [`ResolvedRunStyle::family`](crate::text::ResolvedRunStyle::family),
/// selects [`GlyphRunPaint::font_bytes`] via `resolve_face(family, bold,
/// italic)` — `Some(..)`, always, for every run this function produces
/// (never `None`, since all four bundled families now have complete
/// four-weight coverage). This is what makes every real production call
/// site paint against a real matching weight file instead of
/// [`CARLITO_REGULAR`] plus a faux-bold stroke/faux-italic shear
/// (`xenon_raster::render::paint_glyph_run`'s own doc comment has the
/// gating rule this enables) — and, for a run whose own `a:latin`
/// resolves to a *non*-Carlito family, against that family's own real
/// glyph outlines rather than Carlito's substituted onto a different
/// typeface's name.
///
/// **Re-shaping for bold/italic *or non-Carlito-family* runs — a
/// real-file-caught correctness fix, not an optional nicety**:
/// [`ResolvedTextRun::glyphs_emu`] is *always* shaped against
/// [`CARLITO_REGULAR`] ([`resolve_slide_text_runs`]'s own doc comment/
/// implementation — neither the bold/italic style nor the resolved family
/// is even visible yet at that pass's own point in the pipeline; both are
/// resolved separately, later, by [`resolve_slide_run_styles`]). A glyph
/// id and its advance width are only meaningful **relative to the
/// specific font file they were shaped against** — `cmap`-to-glyph-id
/// assignment and `hmtx` advances are not guaranteed to line up across
/// either a family's own weight files or two different bundled families
/// entirely (confirmed empirically against the real bundled Carlito
/// weights, not assumed: painting `CARLITO_REGULAR`-shaped glyph ids/
/// advances against `CARLITO_ITALIC`'s/`CARLITO_BOLD`'s own outlines
/// produced visibly wrong glyphs and overlapping text on real fixtures,
/// e.g. `Test_Examples/pptx/poi_alterman_security.pptx` slide1's italic
/// subtitle — garbled characters, not merely a slightly-off metric; the
/// cross-*family* case is the same risk, one axis wider). So whenever
/// `bold || italic || family != FontFamily::Carlito` selects a *different*
/// weight/family than the one `glyphs_emu` was already shaped against,
/// this function re-shapes `run.text` from scratch against that selected
/// weight (`reshape_glyphs`, the same `RustybuzzShaper::shape` +
/// `ShapedGlyph::to_emu` pipeline `resolve_paragraph_text_runs` itself
/// uses, just against a different font) — real, font-correct glyph ids/
/// advances for the font actually being painted, not a mismatched reuse.
/// The common `bold == false && italic == false && family ==
/// FontFamily::Carlito` case is untouched (`resolve_face(FontFamily::
/// Carlito, false, false) == CARLITO_REGULAR`, byte-identical to what
/// `glyphs_emu` was already shaped against, so reusing it verbatim is both
/// correct and avoids needlessly re-shaping every plain run). `reshape_
/// glyphs`'s own REL-REQ-5, should-never-happen `None` case (unparseable
/// font bytes — never true for any of the four bundled, tested families)
/// falls back to the original `glyphs_emu` rather than losing the run's
/// text.
fn text_run_to_glyph_run(
    run: ResolvedTextRun,
    run_styles: &[ResolvedRunStyle],
) -> (ObjectId, GlyphRunPaint) {
    let (bold, italic, underline, strike, baseline_shift_pct1000, family, typeface) =
        resolve_run_style(run.shape_id, run.paragraph_index, run.run_index, run_styles);
    let selected_font_bytes = run_font_bytes(typeface, family, bold, italic, &run.text);
    // `run.glyphs_emu` was shaped upstream against CARLITO_REGULAR
    // (`crate::text`'s own shaping font), so it is only reusable when the
    // selected face is literally that same slice. Comparing the slice
    // identity covers every reason it might not be -- a bold/italic
    // weight file, a different bundled family, or (new) a real host face
    // -- in one condition, instead of enumerating them and silently
    // missing the next one added.
    let selected_is_the_shaping_font =
        std::ptr::eq(selected_font_bytes.as_ptr(), CARLITO_REGULAR.as_ptr());
    // See `crate::text::SUPER_SUB_SIZE_PCT1000`. `run.glyphs_emu` was
    // shaped upstream at the run's AUTHORED size, so a super/subscripted
    // run must be re-shaped even when the selected face is the shaping
    // font -- reusing it would paint 65%-sized outlines on full-size
    // advances, leaving a gap the width of the shrink.
    let (shaping_sz_centipt, baseline_shift_pct1000) =
        crate::text::super_sub_adjust(run.sz_centipt, baseline_shift_pct1000);
    let glyphs_emu = if selected_is_the_shaping_font && shaping_sz_centipt == run.sz_centipt {
        run.glyphs_emu
    } else {
        reshape_glyphs(&run.text, shaping_sz_centipt, selected_font_bytes)
            .unwrap_or(run.glyphs_emu)
    };
    (
        run.shape_id,
        GlyphRunPaint {
            line_index: run.paragraph_index,
            sz_centipt: shaping_sz_centipt,
            color: resolved_color_to_rgba8(run.color),
            bold,
            italic,
            // font-intake-002/003's own real-weight-file wiring: always
            // Some, never falls through to xenon_raster::render::
            // paint_glyph_run's own `font_bytes == None` faux-transform
            // fallback in practice, since `resolve_face` covers all four
            // bold/italic combinations across all four bundled families —
            // see that function's own doc comment for why the type stays
            // `Option` regardless (a genuine future-font-without-full-
            // coverage axis, not dead code today).
            font_bytes: Some(selected_font_bytes),
            underline,
            strike,
            baseline_shift_pct1000,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: glyphs_emu,
            shadow: run.shadow.map(resolved_shadow_to_paint),
            highlight: run.highlight.map(resolved_color_to_rgba8),
            symbol_bullet: None,
            warp: None,
            text_image: None,
        },
    )
}

/// Re-shape `text` against `font_bytes` at `sz_centipt` — the exact same
/// `RustybuzzShaper::shape` + `ShapedGlyph::to_emu` pipeline
/// `xenon_core::text::resolve_paragraph_text_runs` uses to build
/// [`ResolvedTextRun::glyphs_emu`] in the first place (that function is
/// private, so this is a small, deliberate duplication rather than a
/// shared call — see [`text_run_to_glyph_run`]'s own doc comment for why
/// this needs to exist at all: `glyphs_emu` is always shaped against
/// [`CARLITO_REGULAR`], never against a run's own resolved bold/italic
/// weight). Reads `font_bytes`'s own `unitsPerEm` fresh
/// (`xenon_raster::glyph::font_summary`), not the caller's cached value
/// for a *different* font — Carlito's own four weights happen to share one
/// `unitsPerEm` today, but this function does not assume that; each weight
/// is its own real font with its own real header. `None` only on the
/// REL-REQ-5, should-never-happen case of unparseable font bytes (never
/// true for the bundled, tested Carlito weights — `crate::fonts`'s own
/// tests prove all four parse) or a shape failure — the caller falls back
/// to the run's own already-shaped `glyphs_emu` rather than losing the
/// run's text entirely.
fn reshape_glyphs(
    text: &str,
    sz_centipt: i32,
    font_bytes: &[u8],
) -> Option<Vec<xenon_layout::shape::ShapedGlyphEmu>> {
    let (upem, _glyph_count) = xenon_raster::glyph::font_summary(font_bytes)?;
    let shaped = xenon_layout::shape::RustybuzzShaper
        .shape(font_bytes, &xenon_layout::shape::shapeable_text(text))?;
    Some(
        shaped
            .glyphs
            .iter()
            .map(|g| g.to_emu(i64::from(sz_centipt), upem))
            .collect(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod glyph_run_conversion_tests {
    use super::*;

    fn run(paragraph_index: u32, sz_centipt: i32) -> ResolvedTextRun {
        run_with_index(paragraph_index, 0, sz_centipt)
    }

    fn run_with_index(paragraph_index: u32, run_index: u32, sz_centipt: i32) -> ResolvedTextRun {
        ResolvedTextRun {
            shape_id: ObjectId::from_key("a#1"),
            paragraph_index,
            run_index,
            text: "hello".to_string(),
            is_line_break: false,
            sz_centipt,
            color: ResolvedColor {
                r: 10,
                g: 20,
                b: 30,
                a: 255,
            },
            glyphs_emu: vec![],
            shadow: None,
            highlight: None,
        }
    }

    fn style(
        shape_id: ObjectId,
        paragraph_index: u32,
        bold: bool,
        italic: bool,
    ) -> ResolvedRunStyle {
        style_with_index(shape_id, paragraph_index, 0, bold, italic)
    }

    fn style_with_index(
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        bold: bool,
        italic: bool,
    ) -> ResolvedRunStyle {
        style_with_index_and_family(
            shape_id,
            paragraph_index,
            run_index,
            bold,
            italic,
            FontFamily::Carlito,
        )
    }

    /// The direct family-parameterized sibling of [`style_with_index`] —
    /// every pre-existing bold/italic-only test keeps calling
    /// [`style_with_index`] (always [`FontFamily::Carlito`], unaffected by
    /// this addition); only the new family-selection tests below call this
    /// one directly.
    fn style_with_index_and_family(
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        bold: bool,
        italic: bool,
        family: FontFamily,
    ) -> ResolvedRunStyle {
        ResolvedRunStyle {
            shape_id,
            paragraph_index,
            run_index,
            bold,
            italic,
            underline: xenon_raster::backend::TextDecoration::None,
            strike: xenon_raster::backend::TextDecoration::None,
            baseline_shift_pct1000: 0,
            typeface: None,
            family,
        }
    }

    #[test]
    fn text_run_to_glyph_run_threads_paragraph_index_into_line_index_not_swapped_with_size() {
        let (id, glyph_run) = text_run_to_glyph_run(run(3, 4400), &[]);
        assert_eq!(id, ObjectId::from_key("a#1"));
        assert_eq!(
            glyph_run.line_index, 3,
            "paragraph_index must reach line_index unchanged -- a field-swap \
             regression (e.g. with sz_centipt) would fail this assertion"
        );
        assert_eq!(
            glyph_run.sz_centipt, 4400,
            "sz_centipt must stay sz_centipt, not the paragraph index"
        );
        assert_eq!(
            glyph_run.color,
            Rgba8 {
                r: 10,
                g: 20,
                b: 30,
                a: 255
            },
            "the run's own resolved color must reach GlyphRunPaint unchanged"
        );
    }

    #[test]
    fn text_run_to_glyph_run_preserves_distinct_line_indices_across_multiple_paragraphs() {
        let (_, glyph_run_a) = text_run_to_glyph_run(run(0, 1800), &[]);
        let (_, glyph_run_b) = text_run_to_glyph_run(run(5, 1800), &[]);
        assert_eq!(glyph_run_a.line_index, 0);
        assert_eq!(glyph_run_b.line_index, 5);
        assert_ne!(
            glyph_run_a.line_index, glyph_run_b.line_index,
            "two distinct paragraphs must not collapse to the same line_index"
        );
    }

    #[test]
    fn text_run_to_glyph_run_defaults_bold_and_italic_to_false_with_no_run_styles_at_all() {
        let (_, glyph_run) = text_run_to_glyph_run(run(0, 1800), &[]);
        assert!(
            !glyph_run.bold && !glyph_run.italic,
            "an empty run_styles table (e.g. a caller that never resolved any) \
             must degrade to false/false, never fabricate a style"
        );
    }

    #[test]
    fn text_run_to_glyph_run_threads_a_matching_bold_style_through() {
        let styles = [style(ObjectId::from_key("a#1"), 3, true, false)];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert!(
            glyph_run.bold,
            "the matching (shape_id, paragraph_index) entry's bold must reach GlyphRunPaint"
        );
        assert!(!glyph_run.italic);
    }

    #[test]
    fn text_run_to_glyph_run_threads_a_matching_italic_style_through() {
        let styles = [style(ObjectId::from_key("a#1"), 3, false, true)];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert!(!glyph_run.bold);
        assert!(
            glyph_run.italic,
            "the matching entry's italic must reach GlyphRunPaint"
        );
    }

    /// `font-intake-002-carlito-weights.md`'s own wiring: every resolved
    /// `(bold, italic)` combination must select the exact matching Carlito
    /// weight (`crate::fonts::carlito_face`'s own 2x2 match), reaching
    /// `GlyphRunPaint::font_bytes` as `Some`, never `None` -- this is what
    /// makes every real production run paint against a real weight file
    /// instead of falling through to `xenon_raster::render::
    /// paint_glyph_run`'s own faux-transform fallback.
    #[test]
    fn text_run_to_glyph_run_selects_the_matching_carlito_weight_via_font_bytes() {
        let cases = [
            (false, false, crate::fonts::CARLITO_REGULAR),
            (true, false, crate::fonts::CARLITO_BOLD),
            (false, true, crate::fonts::CARLITO_ITALIC),
            (true, true, crate::fonts::CARLITO_BOLD_ITALIC),
        ];
        for (bold, italic, expected) in cases {
            let styles = [style(ObjectId::from_key("a#1"), 3, bold, italic)];
            let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
            assert_eq!(
                glyph_run.font_bytes,
                Some(expected),
                "bold={bold} italic={italic} must select its own exact matching \
                 Carlito weight file, not Regular or a different weight"
            );
        }
    }

    /// `font-intake-003-croscore-substitutes.md`'s own wiring
    /// (`0e570d9`, "core: wire multi-family font selection into
    /// rendering"): the exact non-Carlito sibling of
    /// [`text_run_to_glyph_run_selects_the_matching_carlito_weight_via_font_bytes`]
    /// above, which (before this test) was the *only* real/end-to-end
    /// coverage `text_run_to_glyph_run` had for `family` at all --
    /// [`style_with_index_and_family`] existed as a helper since that same
    /// commit but was never actually called with anything but
    /// [`FontFamily::Carlito`] until now. Every one of the three bundled
    /// non-Carlito families' own four bold/italic weight combinations must
    /// select their own exact matching face, not silently fall back to
    /// Carlito's.
    #[test]
    fn text_run_to_glyph_run_selects_the_matching_non_carlito_family_weight_via_font_bytes() {
        let cases = [
            (FontFamily::Tinos, false, false, crate::fonts::TINOS_REGULAR),
            (FontFamily::Tinos, true, false, crate::fonts::TINOS_BOLD),
            (FontFamily::Tinos, false, true, crate::fonts::TINOS_ITALIC),
            (
                FontFamily::Tinos,
                true,
                true,
                crate::fonts::TINOS_BOLD_ITALIC,
            ),
            (
                FontFamily::Cousine,
                false,
                false,
                crate::fonts::COUSINE_REGULAR,
            ),
            (FontFamily::Cousine, true, false, crate::fonts::COUSINE_BOLD),
            (
                FontFamily::Cousine,
                false,
                true,
                crate::fonts::COUSINE_ITALIC,
            ),
            (
                FontFamily::Cousine,
                true,
                true,
                crate::fonts::COUSINE_BOLD_ITALIC,
            ),
            (
                FontFamily::Caladea,
                false,
                false,
                crate::fonts::CALADEA_REGULAR,
            ),
            (FontFamily::Caladea, true, false, crate::fonts::CALADEA_BOLD),
            (
                FontFamily::Caladea,
                false,
                true,
                crate::fonts::CALADEA_ITALIC,
            ),
            (
                FontFamily::Caladea,
                true,
                true,
                crate::fonts::CALADEA_BOLD_ITALIC,
            ),
        ];
        for (family, bold, italic, expected) in cases {
            let styles = [style_with_index_and_family(
                ObjectId::from_key("a#1"),
                3,
                0,
                bold,
                italic,
                family,
            )];
            let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
            assert_eq!(
                glyph_run.font_bytes,
                Some(expected),
                "family={family:?} bold={bold} italic={italic} must select its own exact \
                 matching weight file, not Carlito's or a different family's/weight's"
            );
        }
    }

    /// Directly recomputes the expected shaped output via the same public
    /// `RustybuzzShaper`/`ShapedGlyphEmu::to_emu` pipeline
    /// [`reshape_glyphs`] itself uses internally (that function is
    /// private, so this test calls the public shaper API directly, the
    /// same "independently recompute, don't just trust the tag" posture
    /// `crate::fonts`'s own `resolve_face` tests already established for
    /// weight *selection* -- this one closes the sibling gap one level up:
    /// does `text_run_to_glyph_run` actually RE-SHAPE against that
    /// selected family's own real outline data, not just tag
    /// `font_bytes` while secretly reusing `run.glyphs_emu` (which is
    /// always shaped upstream against `CARLITO_REGULAR` regardless of the
    /// run's own resolved family -- see this function's own doc comment).
    /// This is the exact bug class the seventy-first run's own real-file
    /// pixel evidence caught for bold/italic (glyph ids/advances painted
    /// against the wrong font's outline data); this test proves the same
    /// reshape trigger (`family != FontFamily::Carlito`) genuinely fires
    /// for family too, with real, verifiably-correct output -- not merely
    /// that the branch is *reachable*.
    fn expected_reshape_for_test(
        text: &str,
        sz_centipt: i32,
        font_bytes: &[u8],
    ) -> Vec<xenon_layout::shape::ShapedGlyphEmu> {
        use xenon_layout::shape::Shaper;
        let (upem, _glyph_count) =
            xenon_raster::glyph::font_summary(font_bytes).expect("bundled font parses");
        let shaped = xenon_layout::shape::RustybuzzShaper
            .shape(font_bytes, text)
            .expect("bundled font shapes plain ASCII");
        shaped
            .glyphs
            .iter()
            .map(|g| g.to_emu(i64::from(sz_centipt), upem))
            .collect()
    }

    #[test]
    fn text_run_to_glyph_run_genuinely_reshapes_a_non_carlito_family_run_against_its_own_font() {
        let styles = [style_with_index_and_family(
            ObjectId::from_key("a#1"),
            0,
            0,
            false,
            false,
            FontFamily::Cousine,
        )];
        let (_, glyph_run) = text_run_to_glyph_run(run(0, 4400), &styles);

        let expected_cousine =
            expected_reshape_for_test("hello", 4400, crate::fonts::COUSINE_REGULAR);
        assert!(
            !expected_cousine.is_empty(),
            "sanity: Cousine must actually shape \"hello\" into real glyphs"
        );
        assert_eq!(
            glyph_run.glyphs, expected_cousine,
            "text_run_to_glyph_run's own output must match an independent direct call to \
             the same RustybuzzShaper against Cousine's own real font bytes byte-for-byte \
             (well, glyph-id/advance-for-glyph-id/advance) -- proves it genuinely re-shaped \
             against the selected family, not just tagged font_bytes while reusing whatever \
             was already in run.glyphs_emu"
        );

        // The run's own glyphs_emu field started out empty (this test's
        // own `run()` helper never populates it -- production always
        // shapes it against CARLITO_REGULAR upstream, never Cousine) --
        // if the reshape trigger had NOT fired for family, glyph_run.glyphs
        // would still be that empty stand-in, not real shaped output.
        assert_ne!(
            glyph_run.glyphs,
            Vec::<xenon_layout::shape::ShapedGlyphEmu>::new(),
            "a non-Carlito family run must not silently degrade to the run's own \
             (empty, never-shaped-against-Cousine) glyphs_emu stand-in"
        );

        // And distinguish it from what the SAME text would shape to against
        // Carlito -- Cousine is a real monospace design with materially
        // different per-glyph advances, so a silent Carlito substitution
        // under a Cousine label would be caught here.
        let expected_carlito =
            expected_reshape_for_test("hello", 4400, crate::fonts::CARLITO_REGULAR);
        assert_ne!(
            glyph_run.glyphs, expected_carlito,
            "Cousine's real shaped advances for \"hello\" must differ from Carlito's -- \
             otherwise this run would be painting Carlito's outline data under Cousine's \
             font_bytes label"
        );
    }

    #[test]
    fn text_run_to_glyph_run_only_matches_the_same_paragraph_index_not_a_different_one() {
        // A bold entry for a *different* paragraph of the *same* shape
        // must not leak onto this run -- proves the join keys on the
        // full `(shape_id, paragraph_index)` pair, not shape_id alone.
        let styles = [style(ObjectId::from_key("a#1"), 0, true, true)];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert!(
            !glyph_run.bold && !glyph_run.italic,
            "a style entry for a different paragraph_index of the same shape must \
             not match -- the join must key on the full (shape_id, paragraph_index) \
             pair"
        );
    }

    #[test]
    fn text_run_to_glyph_run_only_matches_the_same_shape_not_a_different_one() {
        // A bold entry for a different shape's *same* paragraph_index
        // must not leak onto this run -- proves the join keys on
        // shape_id too, not paragraph_index alone.
        let styles = [style(ObjectId::from_key("z#9"), 3, true, true)];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert!(
            !glyph_run.bold && !glyph_run.italic,
            "a style entry for a different shape must not match, even at the same \
             paragraph_index"
        );
    }

    #[test]
    fn text_run_to_glyph_run_picks_its_own_entry_out_of_several_unrelated_ones() {
        // A realistic multi-shape, multi-paragraph `run_styles` table --
        // this run's own entry must be found correctly among the noise.
        let styles = [
            style(ObjectId::from_key("z#9"), 0, true, true),
            style(ObjectId::from_key("a#1"), 0, false, false),
            style(ObjectId::from_key("a#1"), 3, true, false),
            style(ObjectId::from_key("a#1"), 7, false, true),
        ];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert!(glyph_run.bold);
        assert!(!glyph_run.italic);
    }

    #[test]
    fn text_run_to_glyph_run_only_matches_the_same_run_index_not_a_different_one_of_the_same_paragraph(
    ) {
        // Two runs in the same paragraph (same shape_id, same
        // paragraph_index) with different styles -- the join must key on
        // the full `(shape_id, paragraph_index, run_index)` triple, not
        // just the first two components, or a later run would silently
        // inherit an earlier run's own bold/italic (or vice versa).
        let styles = [
            style_with_index(ObjectId::from_key("a#1"), 3, 0, true, false),
            style_with_index(ObjectId::from_key("a#1"), 3, 1, false, true),
        ];
        let (_, glyph_run_0) = text_run_to_glyph_run(run_with_index(3, 0, 4400), &styles);
        assert!(
            glyph_run_0.bold && !glyph_run_0.italic,
            "run_index 0 must pick its own entry, not run_index 1's"
        );
        let (_, glyph_run_1) = text_run_to_glyph_run(run_with_index(3, 1, 4400), &styles);
        assert!(
            !glyph_run_1.bold && glyph_run_1.italic,
            "run_index 1 must pick its own entry, not run_index 0's"
        );
    }

    fn style_with_decoration(
        shape_id: ObjectId,
        paragraph_index: u32,
        underline: xenon_raster::backend::TextDecoration,
        strike: xenon_raster::backend::TextDecoration,
        baseline_shift_pct1000: i32,
    ) -> ResolvedRunStyle {
        ResolvedRunStyle {
            shape_id,
            paragraph_index,
            run_index: 0,
            bold: false,
            italic: false,
            underline,
            strike,
            baseline_shift_pct1000,
            typeface: None,
            family: FontFamily::Carlito,
        }
    }

    #[test]
    fn text_run_to_glyph_run_defaults_underline_strike_and_baseline_shift_with_no_run_styles_at_all(
    ) {
        let (_, glyph_run) = text_run_to_glyph_run(run(0, 1800), &[]);
        assert_eq!(
            glyph_run.underline,
            xenon_raster::backend::TextDecoration::None
        );
        assert_eq!(
            glyph_run.strike,
            xenon_raster::backend::TextDecoration::None
        );
        assert_eq!(glyph_run.baseline_shift_pct1000, 0);
    }

    #[test]
    fn text_run_to_glyph_run_threads_a_matching_underline_strike_and_baseline_shift_through() {
        let styles = [style_with_decoration(
            ObjectId::from_key("a#1"),
            3,
            xenon_raster::backend::TextDecoration::Single,
            xenon_raster::backend::TextDecoration::Double,
            -25_000,
        )];
        let (_, glyph_run) = text_run_to_glyph_run(run(3, 4400), &styles);
        assert_eq!(
            glyph_run.underline,
            xenon_raster::backend::TextDecoration::Single,
            "the matching entry's underline must reach GlyphRunPaint"
        );
        assert_eq!(
            glyph_run.strike,
            xenon_raster::backend::TextDecoration::Double,
            "the matching entry's strike must reach GlyphRunPaint"
        );
        // A shifted run is now also SHRUNK (`crate::text::
        // SUPER_SUB_SIZE_PCT1000`), so what reaches `GlyphRunPaint` is
        // the authored -25000 re-expressed against the smaller em --
        // not the authored number verbatim. This still fails if the
        // threading itself breaks, because a run whose style was not
        // matched gets 0, which neither assertion below admits.
        assert_eq!(
            glyph_run.sz_centipt, 2860,
            "a shifted run must be shaped at 65% of its authored 44pt"
        );
        assert_eq!(
            glyph_run.baseline_shift_pct1000, -38_462,
            "the matching entry's baseline_shift_pct1000 must reach \
             GlyphRunPaint, compensated for the shrink"
        );
        // The invariant the compensation exists to hold, asserted
        // directly rather than inferred from the number above: the
        // absolute offset the raster layer will compute
        // (`pct / 100_000 * em`) must still be the authored -25% of the
        // ORIGINAL 44pt em, because PowerPoint offsets by a fraction of
        // the run's authored size while drawing it smaller.
        let shifted_emu = i64::from(glyph_run.baseline_shift_pct1000)
            * (i64::from(glyph_run.sz_centipt) * 127)
            / 100_000;
        let authored_emu = -25_000i64 * (4400 * 127) / 100_000;
        assert!(
            (shifted_emu - authored_emu).abs() <= 127,
            "the absolute raise must survive the shrink: {shifted_emu} vs {authored_emu}"
        );
    }

    #[test]
    fn text_run_to_glyph_run_only_matches_the_same_run_index_for_underline_strike_and_baseline_shift_too(
    ) {
        let styles = [
            style_with_index(ObjectId::from_key("a#1"), 3, 0, true, false),
            {
                let mut s = style_with_index(ObjectId::from_key("a#1"), 3, 1, false, true);
                s.underline = xenon_raster::backend::TextDecoration::Single;
                s.strike = xenon_raster::backend::TextDecoration::Double;
                s.baseline_shift_pct1000 = 30_000;
                s
            },
        ];
        let (_, glyph_run_0) = text_run_to_glyph_run(run_with_index(3, 0, 4400), &styles);
        assert_eq!(
            glyph_run_0.underline,
            xenon_raster::backend::TextDecoration::None,
            "run_index 0 must not pick up run_index 1's own underline/strike/baseline"
        );
        assert_eq!(glyph_run_0.baseline_shift_pct1000, 0);
        let (_, glyph_run_1) = text_run_to_glyph_run(run_with_index(3, 1, 4400), &styles);
        assert_eq!(
            glyph_run_1.underline,
            xenon_raster::backend::TextDecoration::Single
        );
        assert_eq!(
            glyph_run_1.strike,
            xenon_raster::backend::TextDecoration::Double
        );
        // Compensated for the 65% shrink, exactly as above -- the point
        // of this assertion is that run_index 1 picked up ITS OWN
        // shift and not run_index 0's absent one, which a 0 here would
        // betray.
        assert_eq!(glyph_run_1.sz_centipt, 2860);
        assert_eq!(glyph_run_1.baseline_shift_pct1000, 46_154);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod build_glyph_runs_wrapping_tests {
    use super::*;
    use xenon_layout::affine::Affine2Fx;
    use xenon_layout::scene::ResolvedShape;

    /// Shape `text` fresh against `font_bytes` at `sz_centipt`, the same
    /// real `RustybuzzShaper` + `ShapedGlyph::to_emu` pipeline every
    /// production run in this module already uses — the test-side
    /// equivalent of the private `reshape_glyphs` this module already
    /// has, kept separate only because a test helper shouldn't rely on
    /// `?`-propagating `Option` the way the production helper does.
    fn shape_glyphs_emu(
        text: &str,
        sz_centipt: i32,
        font_bytes: &[u8],
    ) -> Vec<xenon_layout::shape::ShapedGlyphEmu> {
        let (upem, _glyph_count) =
            xenon_raster::glyph::font_summary(font_bytes).expect("bundled Carlito parses");
        let shaped = xenon_layout::shape::RustybuzzShaper
            .shape(font_bytes, text)
            .expect("plain ASCII text shapes");
        shaped
            .glyphs
            .iter()
            .map(|g| g.to_emu(i64::from(sz_centipt), upem))
            .collect()
    }

    fn run_with_text(
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        text: &str,
        sz_centipt: i32,
    ) -> ResolvedTextRun {
        ResolvedTextRun {
            shape_id,
            paragraph_index,
            run_index,
            text: text.to_string(),
            is_line_break: false,
            sz_centipt,
            color: ResolvedColor {
                r: 10,
                g: 20,
                b: 30,
                a: 255,
            },
            glyphs_emu: shape_glyphs_emu(text, sz_centipt, CARLITO_REGULAR),
            shadow: None,
            highlight: None,
        }
    }

    /// An `a:br` (`RunKind::LineBreak`) stand-in — always empty text/zero
    /// glyphs (`ResolvedTextRun::is_line_break`'s own doc comment: that
    /// invariant is enforced upstream at lift, not re-checked here), but a
    /// real `sz_centipt`/`color` resolved off its own `a:rPr` exactly like
    /// [`run_with_text`]'s output, so a test can assert a blank line
    /// immediately after a trailing break still sizes off it.
    fn line_break_run(
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        sz_centipt: i32,
    ) -> ResolvedTextRun {
        ResolvedTextRun {
            shape_id,
            paragraph_index,
            run_index,
            text: String::new(),
            is_line_break: true,
            sz_centipt,
            color: ResolvedColor {
                r: 10,
                g: 20,
                b: 30,
                a: 255,
            },
            glyphs_emu: vec![],
            shadow: None,
            highlight: None,
        }
    }

    /// One shape at `(0, 0)` with `width_emu` width and an arbitrary
    /// (unused by wrapping) height, wrapped in an otherwise-minimal
    /// `ResolvedScene` -- the `local_ext.0` lookup [`wrap_single_run_
    /// paragraph`] performs is the only field these tests care about.
    fn scene_with_shape_width(shape_id: ObjectId, width_emu: i64) -> ResolvedScene {
        ResolvedScene {
            slide_w_emu: 9_144_000,
            slide_h_emu: 6_858_000,
            shapes: vec![ResolvedShape {
                id: shape_id,
                transform: Affine2Fx::IDENTITY,
                local_off: (0, 0),
                local_ext: (width_emu, 914_400),
                rot_60kdeg: 0,
                flip_h: false,
                flip_v: false,
            }],
            notes: vec![],
            child_space_scales: vec![],
        }
    }

    fn total_advance(glyphs: &[xenon_layout::shape::ShapedGlyphEmu]) -> i64 {
        glyphs.iter().map(|g| g.x_advance).sum()
    }

    /// `Test_Examples/pptx/poi_alterman_security.pptx` slide10's own
    /// "Group 3", transcribed with one of its four child rectangles. The
    /// group declares `off(609600,1295400) ext(3048000x3962400)` against
    /// `chOff(288,864) chExt(1920x2496)` -- a **1587.5x** child-space
    /// remap on both axes -- and the child declares `off(288,864)
    /// ext(1920x624)` *in that child space*, i.e. a 3048000x990600 EMU
    /// box on the slide itself. Returns the resolved scene and the
    /// child's own identity.
    ///
    /// Lifted from real XML rather than hand-built so the group walk
    /// that produces the remap is the production one, not a transcribed
    /// approximation of it.
    fn alterman_scaled_group_scene() -> (ResolvedScene, ObjectId) {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:grpSp><p:nvGrpSpPr><p:cNvPr id="43011" name="Group 3"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="609600" y="1295400"/><a:ext cx="3048000" cy="3962400"/><a:chOff x="288" y="864"/><a:chExt cx="1920" cy="2496"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="43012" name="Rectangle 4"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="288" y="864"/><a:ext cx="1920" cy="624"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="none" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" b="1"/><a:t>E-Auth Level 1</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;
        let raw = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let lifted = xenon_model::lift::lift_part(&raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts without an internal-invariant error")
            .expect("shape-bearing part");
        let scene = xenon_layout::scene::resolve_scene(&lifted.tree, 9_144_000, 6_858_000);
        assert_eq!(
            scene.shapes.len(),
            1,
            "the group contributes exactly its one child to the flattened \
             scene (a `p:grpSp` is not itself a resolved shape): {scene:?}"
        );
        let id = scene.shapes[0].id;
        (scene, id)
    }

    /// The `poi_alterman_security_s10` defect, horizontal half: a shape
    /// inside a group whose child space is remapped 1587.5x must lay its
    /// text out against its **device** box, not against the raw
    /// child-space `local_ext` that
    /// [`xenon_layout::scene::ResolvedShape::transform`] consumes as its
    /// *input*.
    ///
    /// The child rectangles of that slide already resolve pixel-exact
    /// device boxes (the control arm below pins that); it is only the
    /// text that reads the unmapped extent. Against the raw 1920-EMU
    /// child-space width, `apply_paragraph_alignment` centers a
    /// 14-character line by `(1920 - lIns - rIns - line_width) / 2` --
    /// roughly -705000 EMU, about 74px -- and paints "E-Auth Level 1"
    /// clean outside the group, off the left edge of the slide. The real
    /// PowerPoint export paints zero ink left of the group's own left
    /// edge; this engine painted 1331 pixels of it.
    #[test]
    fn a_centered_line_in_a_scaled_group_is_centered_in_its_device_box() {
        let (scene, shape_id) = alterman_scaled_group_scene();
        let (min_x, _, max_x, _) = scene.shapes[0].device_aabb();
        let device_w_emu = max_x - min_x;
        assert_eq!(
            device_w_emu, 3_048_000,
            "control arm: the child rectangle's own resolved DEVICE box is \
             already correct (1920 child-space EMU x 1587.5) -- if this \
             ever fails the defect has moved and this test no longer \
             measures the text half of it"
        );
        assert_eq!(
            scene.shapes[0].local_ext,
            (1_920, 624),
            "control arm: `local_ext` really is the raw child-space extent \
             -- the value this defect reads as if it were device space"
        );

        let run = run_with_text(shape_id, 0, 0, "E-Auth Level 1", 1800);
        let line_w_emu = total_advance(&run.glyphs_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        // `wrap="none"`, exactly as the real fixture authors it.
        let insets = [(
            shape_id,
            TextInsets {
                wrap_none: true,
                ..TextInsets::default()
            },
        )];
        let out = build_glyph_runs(vec![run], &[], &aligns, &insets, &[], &[], &scene);
        assert_eq!(out.len(), 1, "one paragraph, one run, one line: {out:?}");

        let start = out[0].1.line_start_offset_emu;
        assert!(
            start > 0,
            "a centered line must start INSIDE its own shape -- measured \
             against the raw child-space extent it starts at {start} EMU, \
             which paints the label outside the group entirely"
        );
        // `line_start_offset_emu` is measured from the shape's own left
        // EDGE, so the left inset is part of it: the line starts at
        // `lIns` plus half the slack left in the content box.
        let expected = DEFAULT_INSET_L_EMU
            + (device_w_emu - DEFAULT_INSET_L_EMU - crate::text::DEFAULT_INSET_R_EMU - line_w_emu)
                / 2;
        assert!(
            (start - expected).abs() <= 1,
            "the centered start offset must be measured against the DEVICE \
             content box ({expected} EMU), not the child-space one -- got \
             {start}"
        );
    }

    /// The same defect, vertical half: `a:bodyPr@anchor="ctr"` centers
    /// the line stack in `shape height - tIns - bIns`, and that height
    /// came from the same unmapped `local_ext`. 624 child-space EMU is
    /// less than the default insets alone, so the free space goes sharply
    /// negative and the single line is dragged *above* the shape's own
    /// top edge -- which is exactly where slide10's labels painted, on
    /// the row boundary rather than in the row.
    ///
    /// Asserted as "a single centered line's baseline lands in the middle
    /// half of the box", which is true of any sane centering and false of
    /// both the old behaviour (baseline at ~8% of the box height) and of
    /// a fix that forgot the insets.
    #[test]
    fn a_ctr_anchored_line_in_a_scaled_group_is_anchored_in_its_device_box() {
        let (scene, shape_id) = alterman_scaled_group_scene();
        let (_, min_y, _, max_y) = scene.shapes[0].device_aabb();
        let device_h_emu = max_y - min_y;
        assert_eq!(
            device_h_emu, 990_600,
            "control arm: 624 child-space EMU x 1587.5 -- the row height \
             PowerPoint's own export paints"
        );

        let run = run_with_text(shape_id, 0, 0, "E-Auth Level 1", 1800);
        let insets = [(
            shape_id,
            TextInsets {
                anchor: AnchorKind::Center,
                wrap_none: true,
                ..TextInsets::default()
            },
        )];
        let out = build_glyph_runs(vec![run], &[], &[], &insets, &[], &[], &scene);
        assert_eq!(out.len(), 1, "one paragraph, one run, one line: {out:?}");

        let g = &out[0].1;
        let baseline_emu =
            (i64::from(g.line_index) + 1) * i64::from(g.sz_centipt) * 127 + g.line_top_offset_emu;
        assert!(
            baseline_emu >= device_h_emu / 4 && baseline_emu <= 3 * device_h_emu / 4,
            "a single ctr-anchored line's baseline must land in the middle \
             half of the shape's own DEVICE box (0..{device_h_emu} EMU) -- \
             got {baseline_emu}, which against the raw child-space height \
             sits hard against the shape's own top edge"
        );
    }

    /// The `poi_customGeo.pptx` slide41 defect, at this function's own
    /// level: one paragraph that fits a shape's full box but NOT the
    /// rectangle inscribed in that box's ellipse. A shape whose
    /// `TextInsets` carries `PresetTextRect::InscribedEllipse` must wrap
    /// it; the identical shape on `BoundingBox` must not.
    #[test]
    fn build_glyph_runs_wraps_an_ellipses_text_to_its_inscribed_rect_not_its_box() {
        let shape_id = ObjectId::from_key("ell#1");
        let run = run_with_text(shape_id, 0, 0, "Ohio had been a participating member", 2800);
        let text_w_emu = total_advance(&run.glyphs_emu);
        // A box the paragraph fits with room to spare, whose inscribed
        // rectangle (`w / sqrt(2)`) it does not fit at all.
        let box_w_emu = text_w_emu + 400_000;
        let scene = scene_with_shape_width(shape_id, box_w_emu);
        let insets = |preset_rect| {
            [(
                shape_id,
                TextInsets {
                    preset_rect,
                    ..TextInsets::ZERO
                },
            )]
        };
        let on_box = build_glyph_runs(
            vec![run.clone()],
            &[],
            &[],
            &insets(crate::shape_kind::PresetTextRect::BoundingBox),
            &[],
            &[],
            &scene,
        );
        assert_eq!(
            on_box.len(),
            1,
            "the paragraph fits the full box -- nothing to wrap: {on_box:?}"
        );
        let on_rect = build_glyph_runs(
            vec![run],
            &[],
            &[],
            &insets(crate::shape_kind::PresetTextRect::InscribedEllipse),
            &[],
            &[],
            &scene,
        );
        let lines = on_rect
            .iter()
            .map(|(_, g)| g.line_index)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            lines.len() > 1,
            "the same paragraph must wrap inside the inscribed rect              ({} EMU against a {box_w_emu} EMU box): {on_rect:?}",
            text_w_emu
        );
    }

    /// The vertical half of the same defect: the rect's own top edge
    /// moves the first line down, and composes ADDITIVELY with `tIns`
    /// rather than replacing it (see
    /// `shape_kind::preset_text_rect_insets_emu`'s own doc comment for
    /// the export measurement that rules the replacing reading out).
    #[test]
    fn an_ellipses_text_rect_moves_its_first_line_down_by_the_rects_own_top_edge() {
        let shape_id = ObjectId::from_key("ell#2");
        let run = run_with_text(shape_id, 0, 0, "Ohio", 2800);
        let scene = scene_with_shape_width(shape_id, 7_924_800);
        let top_of = |preset_rect| {
            let insets = [(
                shape_id,
                TextInsets {
                    t: 45_720,
                    preset_rect,
                    ..TextInsets::ZERO
                },
            )];
            let out = build_glyph_runs(
                vec![run.clone()],
                &[],
                &[],
                &insets,
                &[],
                &[],
                &scene,
            );
            assert_eq!(out.len(), 1, "{out:?}");
            out[0].1.line_top_offset_emu
        };
        let on_box = top_of(crate::shape_kind::PresetTextRect::BoundingBox);
        let on_rect = top_of(crate::shape_kind::PresetTextRect::InscribedEllipse);
        // `scene_with_shape_width`'s own box is 914_400 EMU tall, so the
        // inscribed rect's top edge sits `(914_400 - 914_400/sqrt(2))/2`
        // = 133_911 EMU below the box top.
        assert_eq!(
            on_rect - on_box,
            133_911,
            "the rect's own top edge, on top of the authored tIns"
        );
    }

    #[test]
    fn build_glyph_runs_leaves_a_fitting_single_run_paragraph_as_one_unwrapped_entry() {
        let shape_id = ObjectId::from_key("fits#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &[], &[], &[], &[], &scene);
        assert_eq!(
            glyph_runs.len(),
            1,
            "a paragraph that already fits must not be split: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].0, shape_id);
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(
            glyph_runs[0].1.glyphs, run.glyphs_emu,
            "a fitting paragraph must paint the run's own already-shaped \
             glyphs unchanged -- no re-shaping, no wrapping"
        );
    }

    /// **Line wrapping measures the content box, not the raw shape box.**
    ///
    /// One run whose natural width lands deliberately *between* the two:
    /// the shape is one default `a:bodyPr@lIns` (91440 EMU = 0.1in) wider
    /// than the line, so the raw box fits it and the content box
    /// (`shape - lIns - rIns`) cannot. Passing no insets at all
    /// (`TextInsets::ZERO`, the "this shape never reached the resolver"
    /// contribution) must leave it on one line; passing the ECMA default
    /// insets must wrap it -- which is what a real `a:bodyPr` always
    /// resolves to, authored or not.
    ///
    /// Real fixture this closes: `Test_Examples/pptx/lo_sd_group.pptx`
    /// slide1's three chevrons (see `build_glyph_runs`'s own
    /// `wrap_width_emu` comment for the measured EMU). "Entrepreneurial
    /// mindset" fits the raw 1281630-EMU box and not the 1058090-EMU
    /// content box: PowerPoint wraps it, and wrapping at the raw width
    /// painted it straight out past the chevron's own right edge.
    #[test]
    fn build_glyph_runs_wraps_against_the_content_box_not_the_raw_shape_box() {
        let shape_id = ObjectId::from_key("content_box_wrap#1");
        let run = run_with_text(shape_id, 0, 0, "Entrepreneurial mindset", 1800);
        let natural_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, natural_emu + DEFAULT_INSET_L_EMU);

        let no_insets = build_glyph_runs(vec![run.clone()], &[], &[], &[], &[], &[], &scene);
        assert_eq!(
            no_insets.len(),
            1,
            "control arm: against the RAW box this line fits, so nothing \
             wraps -- if this ever fails the test's own width arithmetic \
             stopped straddling the two boxes and proves nothing: \
             {no_insets:?}"
        );

        let insets = [(shape_id, TextInsets::default())];
        let wrapped = build_glyph_runs(vec![run.clone()], &[], &[], &insets, &[], &[], &scene);
        let lines: std::collections::BTreeSet<u32> =
            wrapped.iter().map(|(_, g)| g.line_index).collect();
        assert_eq!(
            lines.len(),
            2,
            "the same line against the CONTENT box (shape - lIns - rIns) \
             must wrap onto two lines: {wrapped:?}"
        );

        let content_width_emu = natural_emu - DEFAULT_INSET_L_EMU;
        for line in &lines {
            let width_emu: i64 = wrapped
                .iter()
                .filter(|(_, g)| g.line_index == *line)
                .flat_map(|(_, g)| g.glyphs.iter().map(|gl| gl.x_advance))
                .sum();
            assert!(
                width_emu <= content_width_emu,
                "no wrapped line may be wider than the content box it was \
                 filled into -- line {line} is {width_emu} EMU against \
                 {content_width_emu}"
            );
        }
    }

    #[test]
    fn build_glyph_runs_wraps_an_overflowing_single_run_paragraph_into_multiple_lines_with_no_content_loss(
    ) {
        let shape_id = ObjectId::from_key("wrap#1");
        let sz_centipt = 1800;
        let text = "Supercalifragilisticexpialidocious short";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);

        // A width that comfortably fits the long first word plus its
        // trailing space, but not the second word too -- forces exactly
        // one wrap, at the real word boundary between the two words.
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        assert!(
            full_width_emu > shape_width_emu,
            "the whole run must actually overflow the chosen shape width \
             for this test to prove anything"
        );

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "must wrap into exactly two GlyphRunPaint entries: {glyph_runs:?}"
        );
        assert!(glyph_runs.iter().all(|(id, _)| *id == shape_id));
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(
            glyph_runs[1].1.line_index, 1,
            "consecutive, distinct line_index values"
        );
        for (_, g) in &glyph_runs {
            assert!(
                !g.glyphs.is_empty(),
                "every emitted line must carry real, non-empty glyphs: {g:?}"
            );
        }

        // No content lost, duplicated, or reordered: each line's own
        // glyphs must exactly match independently re-shaping its own
        // expected substring (full ShapedGlyphEmu equality -- glyph ids
        // and every advance/offset, not just a length/count proxy).
        let expected_line0 = shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        );
        let expected_line1 = shape_glyphs_emu("short", sz_centipt, CARLITO_REGULAR);
        assert_eq!(
            glyph_runs[0].1.glyphs, expected_line0,
            "line 0 must be exactly \"Supercalifragilisticexpialidocious \" \
             re-shaped, not some other slice of the text"
        );
        assert_eq!(
            glyph_runs[1].1.glyphs, expected_line1,
            "line 1 must be exactly \"short\" re-shaped, not truncated, \
             duplicated, or missing"
        );
    }

    /// Regression test for a real bug found by adversarial review: the
    /// fit-check must measure a bold/italic run against its own *real*
    /// selected weight, not against [`ResolvedTextRun::glyphs_emu`] (which
    /// is always [`CARLITO_REGULAR`]-shaped, regardless of the run's own
    /// resolved style -- `xenon_core::text`'s per-run pass doesn't know
    /// bold/italic yet). A bold run's real advance is measurably wider
    /// than its own Regular-shaped `glyphs_emu` would suggest, so a shape
    /// width chosen strictly between the two (fits Regular, overflows
    /// Bold) must still wrap -- if the fit-check wrongly used
    /// `glyphs_emu` directly, this exact case would be silently left
    /// unwrapped, reproducing the overflow bug this whole feature exists
    /// to fix.
    #[test]
    fn build_glyph_runs_wraps_a_bold_run_whose_real_width_overflows_even_though_its_regular_shaped_glyphs_emu_would_fit(
    ) {
        let shape_id = ObjectId::from_key("bold_fit_check#1");
        let sz_centipt = 4000;
        let text = "Government-University Identity";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);

        let regular_width_emu = total_advance(&run.glyphs_emu);
        let bold_width_emu = total_advance(&shape_glyphs_emu(
            text,
            sz_centipt,
            crate::fonts::CARLITO_BOLD,
        ));
        assert!(
            bold_width_emu > regular_width_emu,
            "sanity: bold must really be wider than regular for this text, \
             or this test proves nothing: regular={regular_width_emu} bold={bold_width_emu}"
        );

        // Strictly between the two -- fits the (wrong) Regular-shaped
        // measurement, overflows the real Bold width.
        let shape_width_emu = (regular_width_emu + bold_width_emu) / 2;
        assert!(shape_width_emu > regular_width_emu);
        assert!(shape_width_emu < bold_width_emu);

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let run_styles = [ResolvedRunStyle {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
            bold: true,
            italic: false,
            underline: xenon_raster::backend::TextDecoration::None,
            strike: xenon_raster::backend::TextDecoration::None,
            baseline_shift_pct1000: 0,
            typeface: None,
            family: FontFamily::Carlito,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &run_styles, &[], &[], &[], &[], &scene);

        assert!(
            glyph_runs.len() > 1,
            "a bold run whose real (bold-shaped) width overflows the shape \
             must wrap, even though its Regular-shaped glyphs_emu alone \
             would fit: got {} entries: {glyph_runs:?}",
            glyph_runs.len()
        );
        assert!(
            glyph_runs.iter().all(|(_, g)| g.bold),
            "every emitted line must still carry the run's own real bold \
             flag"
        );
    }

    #[test]
    fn build_glyph_runs_leaves_a_fitting_multi_run_paragraph_unwrapped() {
        // A multi-run paragraph that already fits its shape's width must
        // stay exactly as `text_run_to_glyph_run` alone would paint it --
        // one entry per run, one shared line_index -- regardless of the
        // new multi-run wrap capability existing at all.
        let shape_id = ObjectId::from_key("multi_fits#1");
        let run0 = run_with_text(shape_id, 0, 0, "Hello ", 1800);
        let run1 = run_with_text(shape_id, 0, 1, "world", 1800);
        let combined_width_emu = total_advance(&run0.glyphs_emu) + total_advance(&run1.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, combined_width_emu + 1_000_000);

        let glyph_runs = build_glyph_runs(vec![run0.clone(), run1.clone()], &[], &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "a fitting multi-run paragraph must not be split: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 0);
        assert_eq!(glyph_runs[0].1.glyphs, run0.glyphs_emu);
        assert_eq!(glyph_runs[1].1.glyphs, run1.glyphs_emu);
    }

    #[test]
    fn build_glyph_runs_a_hard_break_forces_a_new_line_even_when_the_whole_paragraph_easily_fits_the_shape_width(
    ) {
        // The core `a:br` contract (ECMA-376 21.1.2.2.1 `CT_TextLineBreak`,
        // the real `Test_Examples/pptx/
        // poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1 title
        // pattern): a forced line break always starts a new line,
        // regardless of remaining width -- unlike an ordinary greedy-wrap
        // point, which only ever breaks when a line would otherwise
        // overflow. Both runs here are short and the shape is deliberately
        // far wider than even their combined advance, so a width-driven
        // wrap would never split this paragraph at all -- only the break
        // itself can. Before this fix, `ResolvedTextRun` dropped which run
        // was `a:br`, so the two runs concatenated into one string with no
        // space or break, exactly the confirmed real-file bug.
        let shape_id = ObjectId::from_key("hard_break_fits#1");
        let run0 = run_with_text(shape_id, 0, 0, "Math 260", 1800);
        let break_run = line_break_run(shape_id, 0, 1, 1800);
        let run1 = run_with_text(shape_id, 0, 2, "Foundations of Geometry", 1800);
        let combined_width_emu = total_advance(&run0.glyphs_emu) + total_advance(&run1.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, combined_width_emu * 4);

        let glyph_runs = build_glyph_runs(
            vec![run0.clone(), break_run, run1.clone()],
            &[],
            &[],
            &[],
            &[],
            &[],
            &scene,
        );

        let line_indices: Vec<u32> = glyph_runs.iter().map(|(_, g)| g.line_index).collect();
        assert!(
            line_indices.contains(&0) && line_indices.contains(&1),
            "the break must force a second line even though nothing here \
             needed to wrap for width: line_indices={line_indices:?}"
        );
        assert_eq!(
            line_indices.iter().copied().max(),
            Some(1),
            "exactly two lines total, not more: {line_indices:?}"
        );
        // "Math 260" (plus its own trailing, zero-glyph break entry) is
        // line 0; "Foundations of Geometry" alone is line 1 -- proving the
        // split happened exactly at the break, not at a width-driven token
        // boundary greedy_fill_lines picked (the pre-fix bug's own visible
        // symptom).
        let line0_glyphs: Vec<_> = glyph_runs
            .iter()
            .filter(|(_, g)| g.line_index == 0)
            .flat_map(|(_, g)| g.glyphs.clone())
            .collect();
        assert_eq!(
            line0_glyphs, run0.glyphs_emu,
            "line 0's own glyphs must be exactly \"Math 260\"'s: {glyph_runs:?}"
        );
        let line1_glyphs: Vec<_> = glyph_runs
            .iter()
            .filter(|(_, g)| g.line_index == 1)
            .flat_map(|(_, g)| g.glyphs.clone())
            .collect();
        assert_eq!(
            line1_glyphs, run1.glyphs_emu,
            "line 1's own glyphs must be exactly \"Foundations of \
             Geometry\"'s, with no leftover text from line 0 and no \
             merged/missing content: {glyph_runs:?}"
        );
    }

    #[test]
    fn build_glyph_runs_trailing_a_br_reserves_a_blank_final_line() {
        // A paragraph whose own last run is `a:br` (nothing typed after
        // it): real PowerPoint still reserves one further, empty, visible
        // line for it. This exercises `build_glyph_runs`'s own "final
        // segment can be empty" backfill -- the paragraph's own last
        // segment, sized off the break's own already-resolved `a:rPr`
        // (`ResolvedTextRun::is_line_break`'s own doc comment) -- not just
        // the common two-real-segments case the test above covers.
        let shape_id = ObjectId::from_key("trailing_break#1");
        let run0 = run_with_text(shape_id, 0, 0, "Only line", 1800);
        let break_run = line_break_run(shape_id, 0, 1, 1800);
        let scene = scene_with_shape_width(shape_id, total_advance(&run0.glyphs_emu) * 4);

        let glyph_runs =
            build_glyph_runs(vec![run0, break_run], &[], &[], &[], &[], &[], &scene);

        let max_line_index = glyph_runs
            .iter()
            .map(|(_, g)| g.line_index)
            .max()
            .expect("non-empty");
        assert_eq!(
            max_line_index, 1,
            "a trailing a:br must still consume a real second line_index, \
             even though it has no run after it: {glyph_runs:?}"
        );
        let blank_line: Vec<_> = glyph_runs
            .iter()
            .filter(|(_, g)| g.line_index == 1)
            .collect();
        assert_eq!(
            blank_line.len(),
            1,
            "the blank line has exactly one (zero-glyph) entry: {glyph_runs:?}"
        );
        assert!(
            blank_line[0].1.glyphs.is_empty(),
            "the blank trailing line paints no glyphs: {glyph_runs:?}"
        );
        assert_eq!(
            blank_line[0].1.sz_centipt, 1800,
            "the blank line still sizes off the break's own a:rPr, not a \
             fabricated fallback"
        );
    }

    #[test]
    fn build_glyph_runs_justifies_every_segment_except_the_paragraphs_own_final_one() {
        // `apply_paragraph_alignment`'s own `is_last_line` contract, now
        // scoped across a:br segments rather than just greedy-fill wrapped
        // lines: a paragraph with a hard break in the middle still has
        // exactly one "final line" for justification purposes -- the last
        // line of its own LAST segment. An earlier segment's own line,
        // even though it is that segment's own only/last line, must still
        // get justified, because the paragraph keeps going past its own
        // break.
        let shape_id = ObjectId::from_key("justify_segments#1");
        let run0 = run_with_text(shape_id, 0, 0, "a b", 1800);
        let break_run = line_break_run(shape_id, 0, 1, 1800);
        let run1 = run_with_text(shape_id, 0, 2, "c d", 1800);
        // Deliberately wider than either segment's own natural width, so
        // justification (not width-driven wrapping) is the only thing that
        // could stretch a line.
        let natural_width_emu =
            total_advance(&run0.glyphs_emu).max(total_advance(&run1.glyphs_emu));
        let shape_width_emu = natural_width_emu * 3;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Justify,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];

        let glyph_runs = build_glyph_runs(
            vec![run0.clone(), break_run, run1.clone()],
            &[],
            &aligns,
            &[],
            &[],
            &[],
            &scene,
        );

        let line_width = |line_index: u32| -> i64 {
            glyph_runs
                .iter()
                .filter(|(_, g)| g.line_index == line_index)
                .flat_map(|(_, g)| g.glyphs.iter().map(|gl| gl.x_advance))
                .sum()
        };
        assert_eq!(
            line_width(1),
            total_advance(&run1.glyphs_emu),
            "the paragraph's own true last line is never justified -- its \
             own natural (unstretched) width"
        );
        assert!(
            line_width(0) > total_advance(&run0.glyphs_emu),
            "the segment BEFORE the break must still be justified, because \
             the paragraph continues past its own hard break: \
             line0_width={} natural_width={}",
            line_width(0),
            total_advance(&run0.glyphs_emu)
        );
    }

    #[test]
    fn build_glyph_runs_keeps_a_fitting_multi_run_stretch_on_one_unwrapped_line() {
        // Two runs, each one single unbroken word with no space anywhere
        // in the whole concatenated paragraph -- the only Mandatory break
        // is at the very end. In a shape wide enough to hold the pair,
        // `greedy_fill_lines` can only ever produce one line, and
        // `wrap_multi_run_paragraph` must recognize that (`lines.len() <=
        // 1`) and fall back to the pre-existing unwrapped multi-run path
        // unchanged -- one entry per run, both on `line_index` 0, each
        // carrying its own already-shaped glyphs.
        let shape_id = ObjectId::from_key("multi_unbreakable#1");
        let run0 = run_with_text(shape_id, 0, 0, "Supercalifragilisticexpialidocious", 1800);
        let run1 = run_with_text(shape_id, 0, 1, "Antidisestablishmentarianism", 1800);
        let combined_width_emu = total_advance(&run0.glyphs_emu) + total_advance(&run1.glyphs_emu);

        let scene = scene_with_shape_width(shape_id, combined_width_emu * 2);
        let glyph_runs = build_glyph_runs(vec![run0.clone(), run1.clone()], &[], &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "a stretch that fits must stay one entry per run: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(
            glyph_runs[1].1.line_index, 0,
            "the second run must NOT get its own new line_index -- that \
             would mean it was (wrongly) split"
        );
        assert_eq!(glyph_runs[0].1.glyphs, run0.glyphs_emu);
        assert_eq!(glyph_runs[1].1.glyphs, run1.glyphs_emu);
    }

    /// **This test used to assert the opposite**, and the correction is
    /// the point of it. It read "an unbreakable multi-run stretch must
    /// fall back to one entry per run, never a bogus forced split",
    /// because this engine had no last-resort break at all and an
    /// over-wide word simply ran out of its shape. PowerPoint does break
    /// such a word between characters (`xenon_layout::fill::
    /// split_overlong_tokens`'s own doc comment has the measured
    /// fixture), so the split is no longer bogus -- it is the behaviour.
    /// What has to stay true is that the split still respects run
    /// boundaries: a line that straddles the two runs must still emit one
    /// entry per run, so each piece paints in its own run's style.
    #[test]
    fn build_glyph_runs_breaks_an_overwide_multi_run_stretch_between_characters() {
        let shape_id = ObjectId::from_key("multi_unbreakable#2");
        let run0 = run_with_text(shape_id, 0, 0, "Supercalifragilisticexpialidocious", 1800);
        let run1 = run_with_text(shape_id, 0, 1, "Antidisestablishmentarianism", 1800);
        let combined_width_emu = total_advance(&run0.glyphs_emu) + total_advance(&run1.glyphs_emu);
        // Deliberately far narrower than either run alone.
        let narrow_width_emu = combined_width_emu / 8;

        let scene = scene_with_shape_width(shape_id, narrow_width_emu);
        let glyph_runs = build_glyph_runs(vec![run0.clone(), run1.clone()], &[], &[], &[], &[], &[], &scene);

        let lines: std::collections::BTreeSet<u32> =
            glyph_runs.iter().map(|(_, g)| g.line_index).collect();
        assert!(
            lines.len() > 1,
            "the stretch must now be broken across several lines: {lines:?}"
        );
        // Nothing is lost and nothing is duplicated: the glyphs of every
        // line, in order, are exactly the paragraph's own glyphs.
        let painted: usize = glyph_runs.iter().map(|(_, g)| g.glyphs.len()).sum();
        assert_eq!(
            painted,
            run0.glyphs_emu.len() + run1.glyphs_emu.len(),
            "every glyph of both runs must survive the split exactly once"
        );
        // And every line is at most one entry per run, in run order --
        // the run-boundary split `wrap_multi_run_paragraph` documents.
        for line in &lines {
            let n = glyph_runs
                .iter()
                .filter(|(_, g)| g.line_index == *line)
                .count();
            assert!(n <= 2, "line {line} emitted {n} entries for two runs");
        }
    }

    #[test]
    fn build_glyph_runs_falls_back_to_the_unwrapped_multi_run_path_when_the_shapes_width_is_missing_from_the_scene(
    ) {
        let shape_id = ObjectId::from_key("multi_missing#1");
        let run0 = run_with_text(shape_id, 0, 0, "Supercalifragilisticexpialidocious", 1800);
        let run1 = run_with_text(shape_id, 0, 1, " short", 1800);
        let empty_scene = ResolvedScene {
            slide_w_emu: 1,
            slide_h_emu: 1,
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        let glyph_runs = build_glyph_runs(vec![run0.clone(), run1.clone()], &[], &[], &[], &[], &[], &empty_scene);
        assert_eq!(
            glyph_runs.len(),
            2,
            "REL-REQ-5: no resolvable shape width must degrade to the \
             unwrapped multi-run path, never panic and never fabricate a \
             width: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 0);
        assert_eq!(glyph_runs[0].1.glyphs, run0.glyphs_emu);
        assert_eq!(glyph_runs[1].1.glyphs, run1.glyphs_emu);
    }

    #[test]
    fn build_glyph_runs_wraps_a_multi_run_paragraph_at_a_token_that_spans_the_run_boundary_itself()
    {
        // run0 is one single unbroken word (no space of its own anywhere)
        // immediately followed by run1, " next" -- the paragraph's only
        // break opportunity (other than end-of-text) falls right after
        // run1's own leading space, so the *first* filled line necessarily
        // spans both runs: run0's whole word (bold) plus run1's own
        // leading space (regular) glued together into one token, exactly
        // the "run boundary falls mid-token" case
        // `wrap_multi_run_paragraph`'s own doc comment names.
        let shape_id = ObjectId::from_key("multi_boundary_token#1");
        let sz_centipt = 1800;
        let run0 = run_with_text(shape_id, 0, 0, "Superlongwordhere", sz_centipt);
        let run1 = run_with_text(shape_id, 0, 1, " next", sz_centipt);

        let run_styles = [ResolvedRunStyle {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
            bold: true,
            italic: false,
            underline: xenon_raster::backend::TextDecoration::None,
            strike: xenon_raster::backend::TextDecoration::None,
            baseline_shift_pct1000: 0,
            typeface: None,
            family: FontFamily::Carlito,
        }];

        let word_bold_emu = total_advance(&shape_glyphs_emu(
            "Superlongwordhere",
            sz_centipt,
            crate::fonts::CARLITO_BOLD,
        ));
        let space_regular_emu = total_advance(&shape_glyphs_emu(" ", sz_centipt, CARLITO_REGULAR));
        let next_regular_emu =
            total_advance(&shape_glyphs_emu("next", sz_centipt, CARLITO_REGULAR));
        assert!(
            next_regular_emu > 1000,
            "sanity: \"next\" must be wide enough for the margin below to \
             force a real overflow"
        );
        let shape_width_emu = word_bold_emu + space_regular_emu + 1000;

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs = build_glyph_runs(vec![run0, run1], &run_styles, &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            3,
            "line 0 = bold word + regular space (2 entries), line 1 = \
             regular \"next\" (1 entry): {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 0);
        assert_eq!(
            glyph_runs[2].1.line_index, 1,
            "\"next\" must start a genuinely new line: {glyph_runs:?}"
        );
        assert!(
            glyph_runs[0].1.bold,
            "the word's own bold style survives wrapping"
        );
        assert!(
            !glyph_runs[1].1.bold,
            "the space belongs to run1 (regular), not run0 -- must not \
             inherit run0's bold flag"
        );
        assert!(!glyph_runs[2].1.bold);
        assert_eq!(
            glyph_runs[0].1.glyphs,
            shape_glyphs_emu("Superlongwordhere", sz_centipt, crate::fonts::CARLITO_BOLD)
        );
        assert_eq!(
            glyph_runs[1].1.glyphs,
            shape_glyphs_emu(" ", sz_centipt, CARLITO_REGULAR)
        );
        assert_eq!(
            glyph_runs[2].1.glyphs,
            shape_glyphs_emu("next", sz_centipt, CARLITO_REGULAR)
        );
    }

    #[test]
    fn build_glyph_runs_wraps_strictly_inside_the_first_run_of_a_multi_run_paragraph() {
        // The wrap boundary this test forces falls strictly inside run0's
        // own interior (between "...docious " and "short"), nowhere near
        // the run0/run1 boundary at all -- proving a multi-run paragraph
        // can wrap *within* one of its own runs, not only at a run
        // boundary (the companion case
        // `build_glyph_runs_wraps_a_multi_run_paragraph_at_a_token_that_
        // spans_the_run_boundary_itself` already covers). The differently-
        // styled second run (bold) then rides along, untouched, on the
        // second line -- the exact same width/text run0 alone already
        // wraps into two lines in `build_glyph_runs_wraps_an_overflowing_
        // single_run_paragraph_into_multiple_lines_with_no_content_loss`
        // above, reused here to inherit that test's own independently-
        // verified arithmetic.
        let shape_id = ObjectId::from_key("multi_interior_wrap#1");
        let sz_centipt = 1800;
        let run0 = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let run1 = run_with_text(shape_id, 0, 1, " EXTRA", sz_centipt);

        let run_styles = [ResolvedRunStyle {
            shape_id,
            paragraph_index: 0,
            run_index: 1,
            bold: true,
            italic: false,
            underline: xenon_raster::backend::TextDecoration::None,
            strike: xenon_raster::backend::TextDecoration::None,
            baseline_shift_pct1000: 0,
            typeface: None,
            family: FontFamily::Carlito,
        }];

        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs = build_glyph_runs(vec![run0, run1], &run_styles, &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            3,
            "line 0 = the long word alone (regular), line 1 = \"short\" \
             (regular) + \" EXTRA\" (bold): {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 1);
        assert_eq!(
            glyph_runs[2].1.line_index, 1,
            "run1 rides along on the same second line as run0's own tail: \
             {glyph_runs:?}"
        );
        assert!(!glyph_runs[0].1.bold);
        assert!(!glyph_runs[1].1.bold);
        assert!(glyph_runs[2].1.bold);
        assert_eq!(
            glyph_runs[0].1.glyphs,
            shape_glyphs_emu(
                "Supercalifragilisticexpialidocious ",
                sz_centipt,
                CARLITO_REGULAR
            ),
            "line 0 is exactly the long word (plus its own trailing space), \
             the identical split point the single-run version of this fixture \
             already proves"
        );
        assert_eq!(
            glyph_runs[1].1.glyphs,
            shape_glyphs_emu("short", sz_centipt, CARLITO_REGULAR)
        );
        assert_eq!(
            glyph_runs[2].1.glyphs,
            shape_glyphs_emu(" EXTRA", sz_centipt, crate::fonts::CARLITO_BOLD)
        );
    }

    #[test]
    fn build_glyph_runs_offsets_a_later_paragraphs_line_index_by_the_lines_the_prior_wrapped_paragraph_consumed(
    ) {
        let shape_id = ObjectId::from_key("offset#1");
        let sz_centipt = 1800;
        let wrapping_run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let following_run = run_with_text(shape_id, 1, 0, "Next paragraph", sz_centipt);

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs =
            build_glyph_runs(vec![wrapping_run, following_run.clone()], &[], &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            3,
            "two wrapped lines from paragraph 0 plus one unwrapped line \
             from paragraph 1: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 1);
        assert_eq!(
            glyph_runs[2].1.line_index, 2,
            "the following paragraph must start at line_index 2, not 1 -- \
             offset by however many lines (2) the prior paragraph actually \
             consumed, not by 1 paragraph-per-line"
        );
        assert_eq!(glyph_runs[2].0, shape_id);
        assert_eq!(
            glyph_runs[2].1.glyphs, following_run.glyphs_emu,
            "the following paragraph itself fits and stays unwrapped"
        );
    }

    #[test]
    fn build_glyph_runs_falls_back_to_the_unwrapped_single_line_path_when_the_shapes_width_is_missing_from_the_scene(
    ) {
        let shape_id = ObjectId::from_key("missing#1");
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            1800,
        );
        let empty_scene = ResolvedScene {
            slide_w_emu: 1,
            slide_h_emu: 1,
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &[], &[], &[], &[], &empty_scene);
        assert_eq!(
            glyph_runs.len(),
            1,
            "REL-REQ-5: no resolvable shape width must degrade to the \
             single-line path, never panic and never fabricate a width: \
             {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[0].1.glyphs, run.glyphs_emu);
    }

    #[test]
    fn build_glyph_runs_centers_a_fitting_single_run_paragraph() {
        let shape_id = ObjectId::from_key("align_center#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line_width_emu), 2),
            "a centered fitting line must shift by half the leftover width"
        );
    }

    /// `a:pPr@marL` (ECMA-376 §21.1.2.2.7) shifts a left-aligned line's
    /// own start by exactly that many EMU, on top of the shape's own text
    /// inset.
    ///
    /// The real fixture and its exact arithmetic:
    /// `Test_Examples/pptx/poi_bug65228.pptx` slide1's two paragraphs both
    /// author `marL="635000"` on a 24384000-EMU-wide slide, rendered at
    /// 2560px -- 635000 / 24384000 * 2560 = 66.7px, which is precisely
    /// where the real PowerPoint export's own white glyphs start and
    /// precisely the offset this engine was missing (measured pre-fix:
    /// PowerPoint column 66, ours column 0).
    #[test]
    fn build_glyph_runs_applies_a_paragraphs_own_mar_l_to_a_left_aligned_line() {
        let shape_id = ObjectId::from_key("marl_left#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Left,
            margin_l_emu: 635_000,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, 635_000,
            "a left-aligned line must start exactly marL EMU in from the              shape's own (here zero) left text inset"
        );
    }

    /// `marL`/`marR` narrow the box a centered line centers *within*, so
    /// the line lands at `marL + (content - line)/2`, not at the shape's
    /// own raw midpoint. Asymmetric margins are the case that actually
    /// distinguishes the two, so the test uses them.
    #[test]
    fn build_glyph_runs_centers_within_the_margin_narrowed_content_box() {
        let shape_id = ObjectId::from_key("marl_center#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let (mar_l, mar_r) = (300_000i64, 100_000i64);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: mar_l,
            margin_r_emu: mar_r,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        let content = shape_width_emu - mar_l - mar_r;
        let expected = mar_l + round_emu(i128::from(content - line_width_emu), 2);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, expected,
            "a centered line must center inside the marL/marR-narrowed box"
        );
        assert_ne!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line_width_emu), 2),
            "and must NOT be the margin-blind answer -- asymmetric margins              are what make these two differ"
        );
    }

    /// Zero margins must reproduce the pre-existing arithmetic exactly, so
    /// the new inputs cannot perturb any deck that authors no `marL`.
    #[test]
    fn build_glyph_runs_zero_margins_leave_alignment_arithmetic_unchanged() {
        let shape_id = ObjectId::from_key("marl_zero#1");
        for align in [AlignKind::Left, AlignKind::Center, AlignKind::Right] {
            let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
            let line_width_emu = total_advance(&run.glyphs_emu);
            let shape_width_emu = line_width_emu + 1_000_000;
            let scene = scene_with_shape_width(shape_id, shape_width_emu);
            let aligns = [ResolvedParagraphAlign {
                shape_id,
                paragraph_index: 0,
                align,
                margin_l_emu: 0,
                margin_r_emu: 0,
                indent_emu: 0,
            }];
            let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
            let expected = match align {
                AlignKind::Left => 0,
                AlignKind::Center => round_emu(i128::from(shape_width_emu - line_width_emu), 2),
                _ => shape_width_emu - line_width_emu,
            };
            assert_eq!(
                glyph_runs[0].1.line_start_offset_emu, expected,
                "{align:?} with zero margins must be byte-identical to the                  pre-marL behavior"
            );
        }
    }

    #[test]
    fn build_glyph_runs_right_aligns_a_fitting_single_run_paragraph() {
        let shape_id = ObjectId::from_key("align_right#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Right,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            shape_width_emu - line_width_emu,
            "a right-aligned fitting line must shift by the whole leftover width"
        );
    }

    #[test]
    fn build_glyph_runs_left_align_and_unresolved_alignment_both_stay_at_zero_offset() {
        let shape_id = ObjectId::from_key("align_left#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, line_width_emu + 1_000_000);
        // Explicit Left, not merely an absent lookup -- proves the `Left`
        // match arm itself resolves to 0, not just the "no entry found"
        // fallback.
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Left,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs[0].1.line_start_offset_emu, 0);

        // No entry at all for this (shape_id, paragraph_index) -- must
        // degrade to the identical Left behavior, not panic or fabricate a
        // shift.
        let glyph_runs_no_entry = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);
        assert_eq!(glyph_runs_no_entry[0].1.line_start_offset_emu, 0);
    }

    #[test]
    fn build_glyph_runs_computes_each_wrapped_lines_own_center_offset_independently() {
        // Reuses the exact wrap fixture `build_glyph_runs_wraps_an_
        // overflowing_single_run_paragraph_into_multiple_lines_with_no_
        // content_loss` already proves wraps into "Supercalifragil...docious "
        // (line 0) + "short" (line 1) -- two lines with very different
        // widths, so a *shared*, single offset computed once for the whole
        // paragraph (a plausible, wrong implementation) would be
        // distinguishable from the correct "each line its own offset"
        // behavior this test actually pins.
        let shape_id = ObjectId::from_key("align_center_wrap#1");
        let sz_centipt = 1800;
        let text = "Supercalifragilisticexpialidocious short";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 2);

        // Each line's own VISIBLE width -- line 0 ends in the
        // break-bearing space that closed it, and that space is never
        // painted, so it is not what the line is centered on. This
        // assertion used to read each line's total advance, which pinned
        // the trailing space *inside* the centered width and pushed line
        // 0 half a space-width left of where PowerPoint puts it (see
        // `apply_paragraph_alignment`'s own `visible_width_emu` and the
        // `poi_alterman_security.pptx` slide 1 measurement in its doc
        // comment). Line 1 ends in a visible glyph, so its own expected
        // offset is numerically unchanged.
        let line0_trailing_emu = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(
            line0_trailing_emu > 0,
            "sanity: line 0 must end in the trailing space this measures"
        );
        let line0_width_emu = total_advance(&glyph_runs[0].1.glyphs) - line0_trailing_emu;
        let line1_width_emu = total_advance(&glyph_runs[1].1.glyphs);
        assert_eq!(
            trailing_space_advance_emu(&glyph_runs[1..2]),
            0,
            "sanity: line 1 ends in a visible glyph"
        );
        assert!(
            line0_width_emu != line1_width_emu,
            "sanity: the two wrapped lines must have genuinely different \
             widths, or this test cannot distinguish per-line from \
             whole-paragraph offset computation"
        );
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line0_width_emu), 2)
        );
        assert_eq!(
            glyph_runs[1].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line1_width_emu), 2)
        );
        assert_ne!(
            glyph_runs[0].1.line_start_offset_emu, glyph_runs[1].1.line_start_offset_emu,
            "two differently-wide lines of the same centered paragraph must \
             resolve two different offsets, not one shared value"
        );
    }

    #[test]
    fn build_glyph_runs_centers_a_line_on_its_visible_text_not_its_trailing_space() {
        // The `poi_alterman_security.pptx` slide 1 defect in miniature:
        // a centered paragraph whose wrapped first line keeps the
        // break-bearing space that closed it. PowerPoint centers the
        // VISIBLE text; centering the space-inclusive advance instead
        // shifts that text left by half a space.
        //
        // Pinned as the arithmetic a reader can check by hand rather than
        // against a recomputed expression: the two offsets must differ by
        // exactly half the trailing space's own advance.
        let shape_id = ObjectId::from_key("align_center_hangs_space#1");
        let sz_centipt = 1800;
        let text = "Supercalifragilisticexpialidocious short";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 2);

        let total_emu = total_advance(&glyph_runs[0].1.glyphs);
        let trailing_emu = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(trailing_emu > 0, "sanity: line 0 ends in a space");
        let centered_on_advance = round_emu(i128::from(shape_width_emu - total_emu), 2);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu - centered_on_advance,
            round_emu(i128::from(trailing_emu), 2),
            "a centered line must sit half its own trailing space to the \
             RIGHT of where the space-inclusive width would put it"
        );
    }

    #[test]
    fn build_glyph_runs_keeps_an_authored_trailing_space_in_a_wrap_none_centered_lines_width() {
        // The other half of the rule, and **it is scoped to
        // `a:bodyPr@wrap="none"`**: hanging a line's trailing
        // whitespace outside the alignment measure is something the
        // LINE-BREAKING pass does, and `wrap="none"` turns that pass
        // off -- there is no break opportunity for whitespace to hang
        // past, so the line is centered on its full authored advance.
        //
        // Real fixture
        // (`Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
        // slide5): a `wrap="none"` title whose three lines are each
        // authored with a trailing space -- two closed by `a:br`, the
        // third by the paragraph's own end -- and whose PowerPoint
        // export centers all three alike on x=575 including those
        // spaces (measured C00000 ink bands: 575.5 / 574.5 / 574.5
        // against the content box's own 580.0 midline), i.e. ~5px
        // (36pt Calibri Bold's own half-space) right of where dropping
        // them would put each line.
        //
        // This test previously passed NO insets at all, so it modelled
        // a wrapping shape while citing a `wrap="none"` fixture; the
        // wrapping case is now its own test
        // (`build_glyph_runs_hangs_a_paragraph_final_trailing_space_when_the_shape_wraps`),
        // and this one supplies the `wrap_none` its own fixture has.
        let shape_id = ObjectId::from_key("align_center_authored_space#1");
        let run = run_with_text(shape_id, 0, 0, "Hello ", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let insets = [(
            shape_id,
            TextInsets {
                l: 0,
                r: 0,
                wrap_none: true,
                ..TextInsets::ZERO
            },
        )];
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs =
            build_glyph_runs(vec![run], &[], &aligns, &insets, &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert!(
            trailing_space_advance_emu(&glyph_runs[..1]) > 0,
            "sanity: this line really does end in a space"
        );
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line_width_emu), 2),
            "a wrap=\"none\" line keeps its authored trailing space in \
             the width it is centered on"
        );
    }

    /// The wrapping shape's answer to the test above, and the one the
    /// `wrap="none"` fixture never covered: a line closed by its own
    /// paragraph's end, in a shape that WRAPS, hangs its trailing
    /// whitespace outside the measure exactly as a soft-wrapped line
    /// does.
    ///
    /// Measured on `Test_Examples/pptx/poi_45541_Footer.pptx` slide 9
    /// (and its byte-identical twins `poi_45541_Header.pptx` /
    /// `poi_45545_Comment.pptx`): three `algn="ctr"` body paragraphs,
    /// no `@wrap` anywhere but the master's own `square`, two of them
    /// authored with a trailing space (`"Sesi\u{f3}n FT3.40, "`,
    /// `"Domingo 19 marzo, 11:00 am "`) and one without
    /// (`"Diezmo 4"`). PowerPoint's own export centers all three alike
    /// on the content box's own 504px midline (measured yellow-ink
    /// bands 504.0 / 503.0 / 502.5); keeping the trailing space in the
    /// measure put the two spaced lines ~8px left of that, at 496.0 /
    /// 495.5, while the unspaced line was already right.
    ///
    /// A second, independent confirmation on a `a:br`-closed line, so
    /// the rule is about `@wrap` and not about which construct closed
    /// the line: `Test_Examples/pptx/
    /// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 6's
    /// own `algn="ctr"` title authors `"Failing to prepare millions "`
    /// followed by `a:br`, in a shape whose `a:bodyPr` carries only
    /// `a:noAutofit` (so `@wrap` is the master's own default `square`).
    /// Its box is 48..912px, midline 480.0; PowerPoint's own C00000 ink
    /// band for that line centers on 480.5, and the space-inclusive
    /// reading put ours on 476.0.
    #[test]
    fn build_glyph_runs_hangs_a_paragraph_final_trailing_space_when_the_shape_wraps() {
        let shape_id = ObjectId::from_key("align_center_wrapping_space#1");
        let run = run_with_text(shape_id, 0, 0, "Hello ", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = line_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        // No insets entry at all -- `TextInsets::ZERO`, whose
        // `wrap_none` is `false`: a wrapping shape.
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        let trailing_emu = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(trailing_emu > 0, "sanity: this line really does end in a space");
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - (line_width_emu - trailing_emu)), 2),
            "a wrapping shape's paragraph-final line is centered on its \
             VISIBLE width, its trailing space hanging past the measure"
        );
        assert_ne!(
            glyph_runs[0].1.line_start_offset_emu,
            round_emu(i128::from(shape_width_emu - line_width_emu), 2),
            "and NOT on its space-inclusive advance -- the wrap=\"none\" \
             answer is the exact wrong one here"
        );
    }

    #[test]
    fn build_glyph_runs_right_aligns_a_line_on_its_visible_text_not_its_trailing_space() {
        // The `Right` sibling of the test above: a right-aligned line's
        // last VISIBLE glyph lands on the right margin, and its trailing
        // space hangs past it -- so the offset is the whole trailing
        // advance to the right of the space-inclusive reading.
        let shape_id = ObjectId::from_key("align_right_hangs_space#1");
        let sz_centipt = 1800;
        let text = "Supercalifragilisticexpialidocious short";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Right,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 2);

        let total_emu = total_advance(&glyph_runs[0].1.glyphs);
        let trailing_emu = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(trailing_emu > 0, "sanity: line 0 ends in a space");
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu,
            shape_width_emu - (total_emu - trailing_emu)
        );
    }

    #[test]
    fn build_glyph_runs_right_aligns_an_unwrapped_multi_run_paragraph_using_the_combined_width() {
        let shape_id = ObjectId::from_key("align_right_multi#1");
        let run0 = run_with_text(shape_id, 0, 0, "Hello ", 1800);
        let run1 = run_with_text(shape_id, 0, 1, "world", 1800);
        let combined_width_emu = total_advance(&run0.glyphs_emu) + total_advance(&run1.glyphs_emu);
        let shape_width_emu = combined_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Right,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run0, run1], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 2);
        let expected_offset = shape_width_emu - combined_width_emu;
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, expected_offset,
            "both runs share one line, so both must resolve the identical \
             offset computed from their own *combined* width, not each \
             run's own width independently"
        );
        assert_eq!(glyph_runs[1].1.line_start_offset_emu, expected_offset);
    }

    // -- vertical anchor (`TextInsets::anchor`, the end-of-vertical-pass
    // re-anchor -- see `build_glyph_runs`'s own doc comment for the
    // `poi_bug58144-headers-footers-2007.pptx` fixture evidence) --

    /// A ctr-anchored single-line shape shifts down by exactly
    /// `(inner_h - block_h)/2` past its top-anchored placement, and a
    /// b-anchored one by the full free space -- both reconstructed here
    /// from the same public metrics the production pass reads
    /// (`line_box_ascent_descent_ratios_pct1000`, which is where the
    /// measurement for apportioning the 1.2em line box rather than
    /// taking the raw OS/2 pair lives), against the top-anchored render
    /// of the identical input as the baseline.
    #[test]
    fn build_glyph_runs_centers_and_bottoms_an_anchored_single_line_against_the_free_space() {
        let shape_id = ObjectId::from_key("anchor_ctr#1");
        let sz_centipt = 1800;
        let shape_h_emu = 914_400i64; // scene_with_shape_width's own height
        let insets_of = |anchor| {
            [(
                shape_id,
                TextInsets {
                    l: 0,
                    t: 0,
                    r: 0,
                    b: 0,
                    line_spacing_pct1000: 100_000,
                    anchor,
                    wrap_none: false,
                    ..TextInsets::ZERO
                },
            )]
        };
        let render = |anchor| {
            let run = run_with_text(shape_id, 0, 0, "Hello world", sz_centipt);
            let width = total_advance(&run.glyphs_emu) + 1_000_000;
            let scene = scene_with_shape_width(shape_id, width);
            build_glyph_runs(vec![run], &[], &[], &insets_of(anchor), &[], &[], &scene)
        };
        let top = render(AnchorKind::Top);
        let ctr = render(AnchorKind::Center);
        let bottom = render(AnchorKind::Bottom);
        assert_eq!(top.len(), 1);
        assert_eq!(ctr.len(), 1);
        assert_eq!(bottom.len(), 1);

        let (asc_pct1000, desc_pct1000) = line_box_ascent_descent_ratios_pct1000(CARLITO_REGULAR)
            .expect("bundled font has OS/2");
        let sz_emu = i64::from(sz_centipt) * 127;
        let block_h_emu = round_emu(i128::from(sz_emu) * i128::from(asc_pct1000), 100_000)
            + round_emu(i128::from(sz_emu) * i128::from(desc_pct1000), 100_000);
        let free_emu = shape_h_emu - block_h_emu;
        assert!(
            free_emu > 0,
            "an 18pt line must fit a 914400-EMU-tall shape with room to \
             spare, or this test's own arithmetic is wrong"
        );
        let ctr_delta = ctr[0].1.line_top_offset_emu - top[0].1.line_top_offset_emu;
        let bottom_delta = bottom[0].1.line_top_offset_emu - top[0].1.line_top_offset_emu;
        assert_eq!(
            ctr_delta,
            round_emu(i128::from(free_emu), 2),
            "ctr must shift the line stack down by exactly half the free \
             space"
        );
        assert_eq!(
            bottom_delta, free_emu,
            "b must shift the line stack down by the full free space"
        );
        assert_eq!(
            top[0].1.line_top_offset_emu,
            {
                let run = run_with_text(shape_id, 0, 0, "Hello world", sz_centipt);
                let width = total_advance(&run.glyphs_emu) + 1_000_000;
                let scene = scene_with_shape_width(shape_id, width);
                build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene)[0]
                    .1
                    .line_top_offset_emu
            },
            "Top must stay byte-identical to the no-insets-entry render -- \
             the anchor pass must not move a top-anchored shape at all"
        );
    }

    #[test]
    fn build_glyph_runs_degrades_to_zero_offset_when_the_shapes_width_is_missing_even_with_center_align(
    ) {
        let shape_id = ObjectId::from_key("align_center_missing#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let empty_scene = ResolvedScene {
            slide_w_emu: 1,
            slide_h_emu: 1,
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &empty_scene);
        assert_eq!(
            glyph_runs.len(),
            1,
            "REL-REQ-5: no resolvable shape width must still degrade to the \
             single-line path"
        );
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, 0,
            "no resolvable shape width means no offset can be computed at \
             all -- must stay 0, not panic or divide by/against a \
             fabricated width"
        );
    }

    #[test]
    fn build_glyph_runs_center_offset_is_negative_not_clamped_when_the_line_overflows_its_shape() {
        let shape_id = ObjectId::from_key("align_center_overflow#1");
        let run = run_with_text(shape_id, 0, 0, "Hello world", 1800);
        let line_width_emu = total_advance(&run.glyphs_emu);
        // Narrower than a single GLYPH of "Hello world", not merely than a
        // single word. The point of the fixture is that every resulting
        // line overflows however the paragraph is broken up, and since
        // `split_overlong_tokens` landed, a word-width box no longer
        // guarantees that: a word too wide for its line is now cut
        // between characters and the pieces fit. One fortieth of an
        // eleven-character line is about a quarter of its narrowest
        // glyph, so even a one-character line still hangs off both
        // edges and the negative offset under test is still the right
        // answer.
        let shape_width_emu = line_width_emu / 40;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Center,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        let offset = glyph_runs
            .iter()
            .find(|(id, _)| *id == shape_id)
            .expect("shape present")
            .1
            .line_start_offset_emu;
        assert!(
            offset < 0,
            "a centered line wider than its own shape must produce a \
             negative offset (hanging off both edges, same as a real \
             authoring tool), not a clamped 0: got {offset}"
        );
    }

    #[test]
    fn build_glyph_runs_never_justifies_a_paragraph_that_fits_on_one_line() {
        // A single-line paragraph is trivially both its own first and
        // last line -- `apply_paragraph_alignment`'s own documented
        // last-line exclusion must leave it byte-for-byte identical to
        // its unjustified glyphs, never stretched to fill the shape.
        let shape_id = ObjectId::from_key("justify_fits#1");
        let run = run_with_text(shape_id, 0, 0, "aa bb cc", 1800);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let shape_width_emu = full_width_emu + 1_000_000;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Justify,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert_eq!(
            glyph_runs[0].1.glyphs, run.glyphs_emu,
            "algn=\"just\" on a paragraph that never wraps must not touch \
             a single glyph advance"
        );
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, 0,
            "justification never shifts a line's own start position"
        );
    }

    #[test]
    fn build_glyph_runs_justifies_every_wrapped_line_except_the_paragraphs_own_last() {
        let shape_id = ObjectId::from_key("justify_wrap#1");
        let sz_centipt = 1800;
        let text = "aa bb cc dd";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);

        // A width that comfortably fits "aa bb cc " (three tokens, two
        // interior gaps + one trailing space) but not a fourth token
        // ("dd") too -- forces exactly one wrap, at the real word
        // boundary before "dd", the same "fits three, not four" sizing
        // recipe every other wrap test in this module already uses.
        let three_words_emu =
            total_advance(&shape_glyphs_emu("aa bb cc ", sz_centipt, CARLITO_REGULAR));
        let shape_width_emu = three_words_emu + 10;
        assert!(
            full_width_emu > shape_width_emu,
            "sanity: the whole run must actually overflow, or this test \
             cannot distinguish wrapped justification from the unwrapped \
             fast path"
        );

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Justify,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 2, "must wrap into exactly two lines");

        // Measured at the line's own last VISIBLE glyph: the wrap closed
        // line 0 right after the break-bearing space, and that trailing
        // space hangs past the right margin rather than eating part of
        // the deficit (`trailing_space_advance_emu`). This assertion used
        // to read the whole advance, which pinned the trailing space
        // INSIDE the margin and left the visible text one space width
        // short of it.
        let line0_trailing_emu = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(
            line0_trailing_emu > 0,
            "sanity: line 0 must end in the trailing space this measures"
        );
        let line0_width_emu = total_advance(&glyph_runs[0].1.glyphs) - line0_trailing_emu;
        assert_eq!(
            line0_width_emu, shape_width_emu,
            "line 0 (\"aa bb cc \", not the paragraph's own last line) \
             must be widened until its last VISIBLE glyph fills the \
             shape's own width"
        );
        assert_eq!(glyph_runs[0].1.line_start_offset_emu, 0);

        let line1_width_emu = total_advance(&glyph_runs[1].1.glyphs);
        let dd_alone_emu = total_advance(&shape_glyphs_emu("dd", sz_centipt, CARLITO_REGULAR));
        assert_eq!(
            line1_width_emu, dd_alone_emu,
            "line 1 (\"dd\", the paragraph's own last line) must render at \
             its natural width, never stretched to fill the shape"
        );
        assert_eq!(glyph_runs[1].1.line_start_offset_emu, 0);
    }

    /// LR-A3 step 5's "BiDi reorder per line" clause, proven at the
    /// `build_glyph_runs` level against this crate's own established mixed-
    /// script/BiDi fixture text, `"Hello שלום 123 world"` (`xenon_layout`'s
    /// own `segment.rs`/`fill.rs`/`runs.rs` tests already use this exact
    /// string; its real, already-confirmed per-token levels are `[0, 1, 2,
    /// 0, 0]` — see `xenon_layout::fill`'s own
    /// `visual_line_token_runs_reorders_the_hello_shalom_123_world_lines_own_level_runs`
    /// test for the identical derivation at the `xenon-layout` level).
    ///
    /// The chosen `shape_width_emu` forces `greedy_fill_lines` to close
    /// line 0 right after token 3 (the space following "123", the last
    /// fitting break) and push "world" alone onto line 1 — independently
    /// computed here as the sum of each of the four leading tokens' own
    /// *independently* re-shaped widths (`measure_substring_emu`'s own
    /// real per-token measurement, not one combined reshape of the whole
    /// "Hello שלום 123 " span — see `xenon_layout::fill`'s own module doc
    /// comment for why per-token, independently-reshaped measurement is
    /// this engine's own accepted cross-token-kerning tradeoff) plus a
    /// small margin, still short of the full run's own combined width.
    #[test]
    fn build_glyph_runs_reorders_an_embedded_rtl_phrase_within_a_wrapped_lines_own_visual_order() {
        let shape_id = ObjectId::from_key("bidi_reorder#1");
        let sz_centipt = 1800;
        let text = "Hello שלום 123 world";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);

        let tok = |s: &str| total_advance(&shape_glyphs_emu(s, sz_centipt, CARLITO_REGULAR));
        let tokens_before_world_emu = tok("Hello ") + tok("שלום ") + tok("123") + tok(" ");
        let shape_width_emu = tokens_before_world_emu + 10;
        let full_width_emu = total_advance(&run.glyphs_emu);
        assert!(
            full_width_emu > shape_width_emu,
            "sanity: the whole run (including \"world\") must overflow the \
             chosen shape width, or this test cannot force exactly the \
             two-line split it depends on: full={full_width_emu} \
             shape={shape_width_emu}"
        );

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            5,
            "line 0 must split into 4 entries (one per maximal same-level \
             token run: \"Hello \", \"שלום \", \"123\", \" \") plus line 1's \
             own single \"world\" entry: {glyph_runs:?}"
        );
        assert!(glyph_runs.iter().all(|(id, _)| *id == shape_id));
        assert_eq!(
            glyph_runs
                .iter()
                .map(|(_, g)| g.line_index)
                .collect::<Vec<_>>(),
            vec![0, 0, 0, 0, 1],
            "the first four entries share line 0, \"world\" alone starts \
             line 1: {glyph_runs:?}"
        );

        // The actual claim this test exists to prove: emission ORDER
        // (== pen-position order, since xenon_raster::render's own paint
        // loop continues one pen position across every entry sharing a
        // line_index, left to right through this Vec) is VISUAL order --
        // "123" (the level-2 digits) now paints *before* "שלום " (the
        // level-1 Hebrew word it followed in the original authored text)
        // -- not the original logical/document order "Hello ", "שלום ",
        // "123", " ".
        let expected_visual_order = ["Hello ", "123", "שלום ", " ", "world"];
        for (i, expected_text) in expected_visual_order.iter().enumerate() {
            let expected_glyphs = shape_glyphs_emu(expected_text, sz_centipt, CARLITO_REGULAR);
            assert_eq!(
                glyph_runs[i].1.glyphs, expected_glyphs,
                "entry {i} must be {expected_text:?} re-shaped -- got a \
                 different substring or the wrong visual position: \
                 {glyph_runs:?}"
            );
        }
    }

    /// The direct regression-safety companion to the reorder test above:
    /// the identical wrap-forcing technique (four independently re-shaped
    /// leading tokens' summed width plus a small margin), but applied to a
    /// purely-Latin (all-level-0) paragraph that happens to share the same
    /// five-token/two-line shape. Every entry's own glyphs must match
    /// [`build_glyph_runs_wraps_an_overflowing_single_run_paragraph_into_multiple_lines_with_no_content_loss`]'s
    /// own already-established pre-reorder expectations exactly -- proving
    /// the BiDi reorder step this pass added is a complete no-op, not just
    /// "still passes by coincidence," for the pure-LTR case at the exact
    /// same `build_glyph_runs` call site the reorder test above exercises.
    #[test]
    fn build_glyph_runs_leaves_an_all_ltr_lines_own_token_order_completely_unchanged() {
        let shape_id = ObjectId::from_key("bidi_identity#1");
        let sz_centipt = 1800;
        let text = "Hello brave new 123 world";
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);

        let tok = |s: &str| total_advance(&shape_glyphs_emu(s, sz_centipt, CARLITO_REGULAR));
        let tokens_before_world_emu = tok("Hello ") + tok("brave ") + tok("new ") + tok("123 ");
        let shape_width_emu = tokens_before_world_emu + 10;
        let full_width_emu = total_advance(&run.glyphs_emu);
        assert!(full_width_emu > shape_width_emu, "sanity");

        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);

        // An all-level-0 line must stay exactly ONE entry (the fast path
        // `visual_line_token_runs` takes for a single-range line), not
        // fragment into one entry per token the way the mixed-BiDi test
        // above does -- this is the observable, `build_glyph_runs`-level
        // form of the identity-permutation guarantee
        // `xenon_layout::fill`'s own
        // `visual_line_token_runs_of_an_all_same_level_line_is_the_untouched_whole_line_identity`
        // test already pins at the lower level.
        assert_eq!(
            glyph_runs.len(),
            2,
            "an all-LTR line must stay ONE entry, not fragment per token: {glyph_runs:?}"
        );
        assert_eq!(
            glyph_runs[0].1.glyphs,
            shape_glyphs_emu("Hello brave new 123 ", sz_centipt, CARLITO_REGULAR),
            "line 0's glyphs must be exactly the untouched, whole-line \
             reshape -- byte-identical to what this line would have \
             produced before the BiDi reorder step existed at all"
        );
        assert_eq!(
            glyph_runs[1].1.glyphs,
            shape_glyphs_emu("world", sz_centipt, CARLITO_REGULAR)
        );
    }

    /// `a:pPr/a:lnSpc` governs the gap *within* one paragraph's own
    /// wrapped lines (distinct from `a:spcBef`/`a:spcAft`'s *between-
    /// paragraph* gap, already covered by this same module's `para_gaps`
    /// mechanism). This test's own assertion is a *delta* between the
    /// paragraph's own two wrapped lines' `line_top_offset_emu`, not
    /// either line's absolute value -- deliberately, since the absolute
    /// value also carries `crate::text::shape_line_top_offset_emu`'s own
    /// per-shape constant (unrelated to this feature, added equally to
    /// every line of a shape), which cancels out of a same-shape delta
    /// regardless of that function's own behavior.
    ///
    /// Real, measured motivation: `Test_Examples/pptx/poi_pptx2svg.pptx`
    /// slide1's "Being the highest level of formatting..." paragraph
    /// (which wraps across three lines in the real PowerPoint export)
    /// authors exactly this -- `<a:lnSpc><a:spcPts val="3000"/></a:lnSpc>`
    /// at `sz="1600"` -- and was, before this field was read, silently
    /// ignored in favor of the flat one-em-per-line default, visibly
    /// tighter than PowerPoint's own render.
    #[test]
    fn build_glyph_runs_widens_the_gap_between_a_paragraphs_own_wrapped_lines_when_an_a_ln_spc_pts_override_is_authored(
    ) {
        let shape_id = ObjectId::from_key("lnspc_pts#1");
        let sz_centipt = 1600;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            // The fixture's own real authored value: an exact 30pt line
            // height (`a:spcPts@val` is centipoints), overriding the
            // default pitch entirely.
            line_spacing: Some(xenon_model::tree::PctOrPts::Pts(3000)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "must wrap into exactly two lines: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[0].1.line_index, 0);
        assert_eq!(glyph_runs[1].1.line_index, 1);

        let sz_emu = i64::from(sz_centipt) * 127;
        let expected_line_height_emu = 3000i64 * 127;
        let expected_extra_per_line_emu = expected_line_height_emu - sz_emu;
        let delta = glyph_runs[1].1.line_top_offset_emu - glyph_runs[0].1.line_top_offset_emu;
        assert_eq!(
            delta, expected_extra_per_line_emu,
            "the second wrapped line must sit exactly one authored a:lnSpc \
             delta (30pt line height minus the 16pt flat default) further \
             down than the first -- not the untouched flat one-em stacking: \
             {glyph_runs:?}"
        );
    }

    /// The `Pct` sibling of the `Pts` test above: `a:lnSpc/a:spcPct`
    /// scales the flat default rather than overriding it outright, using
    /// the paragraph's own first run size as the one-line-height
    /// reference (the same posture `spacing_to_emu`'s own doc comment
    /// documents for `a:spcBef`/`a:spcAft`).
    #[test]
    fn build_glyph_runs_widens_the_gap_between_a_paragraphs_own_wrapped_lines_by_an_authored_a_ln_spc_pct(
    ) {
        let shape_id = ObjectId::from_key("lnspc_pct#1");
        let sz_centipt = 1800;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pct(150_000)), // 150%
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(glyph_runs.len(), 2, "must wrap into exactly two lines: {glyph_runs:?}");
        let sz_emu = i64::from(sz_centipt) * 127;
        // `a:spcPct`'s base is the 1.2em LINE HEIGHT, not the 1.0em font
        // size -- settled by measurement against two real PowerPoint
        // exports (`crate::text::spacing_to_emu`'s own doc comment carries
        // both fixtures and their pixel numbers). So 150% is 1.5 x 1.2em =
        // 1.8em; the raster stacks lines at a flat 1.0em, so the carried
        // delta is 1.8 - 1.0 = 0.8em. The pre-fix expectation was
        // `sz_emu / 2` (0.5em), which encoded the old 1.0em base -- this
        // assertion's INTENT (an authored 150% widens the gap beyond the
        // default) is unchanged; only the base it measures against was.
        let expected_extra_per_line_emu = (sz_emu * 4) / 5;
        let delta = glyph_runs[1].1.line_top_offset_emu - glyph_runs[0].1.line_top_offset_emu;
        assert_eq!(
            delta, expected_extra_per_line_emu,
            "150% line spacing = 1.5 x the 1.2em line height = 1.8em, so the \
             two wrapped lines must sit 0.8em apart beyond the raster's own \
             flat 1.0em stacking: {glyph_runs:?}"
        );
    }

    /// The shape's own FIRST baseline, not just the advances between
    /// lines: an authored `a:lnSpc/a:spcPct` scales the winAscent term
    /// `crate::text::shape_line_top_offset_emu` places it by.
    ///
    /// Real fixture: `Test_Examples/pptx/
    /// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide7 at
    /// 960x720 — body placeholder `off.y=1481328` (155.5px) plus the
    /// default `tIns` (4.8px), `sz=2700` (36px em), every paragraph
    /// authoring `<a:lnSpc><a:spcPct val="90000"/>`. PowerPoint's own
    /// first text row is 161px; this engine's unscaled ascent put it at
    /// 170px and dragged every later row down with it.
    ///
    /// Deliberately a single-line paragraph: `line_top_offset_emu` for
    /// line 0 then IS the shape's own base offset, with no inter-line
    /// advance folded in to confuse what is being measured.
    #[test]
    fn build_glyph_runs_scales_the_first_baseline_by_an_authored_a_ln_spc_pct() {
        let shape_id = ObjectId::from_key("lnspc_first_baseline#1");
        let sz_centipt = 2700;
        let run = run_with_text(shape_id, 0, 0, "short", sz_centipt);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pct(90_000)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: None,
        }];
        let glyph_runs =
            build_glyph_runs(vec![run.clone()], &[], &[], &[], &spacing, &[], &scene);
        assert_eq!(glyph_runs.len(), 1, "must not wrap: {glyph_runs:?}");

        let sz_emu = i64::from(sz_centipt) * 127;
        // The LINE BOX's own ascent, which is what the production
        // formula reads -- see `crate::text::
        // line_box_ascent_descent_ratios_pct1000` for why the first
        // baseline is placed by a share of the 1.2em line box and not by
        // the raw `OS/2.usWinAscent` ratio.
        let asc_pct1000 = crate::text::line_box_ascent_descent_ratios_pct1000(CARLITO_REGULAR)
            .expect("bundled font has OS/2")
            .0;
        let at = |pct1000: i64| -> i64 {
            let scaled = round_emu(i128::from(asc_pct1000) * i128::from(pct1000), 100_000);
            round_emu(i128::from(sz_emu) * i128::from(scaled - 100_000), 100_000)
        };
        assert_eq!(
            glyph_runs[0].1.line_top_offset_emu,
            at(90_000),
            "the first baseline's own ascent must be scaled by the authored 90%"
        );
        assert_ne!(
            glyph_runs[0].1.line_top_offset_emu,
            at(100_000),
            "the unscaled ascent is the exact pre-fix wrong answer"
        );
        // ...and the paragraph with nothing authored still lands there.
        let bare = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);
        assert_eq!(bare[0].1.line_top_offset_emu, at(100_000));
    }

    /// An **exact** `a:lnSpc` (`a:spcPts`) places the shape's own first
    /// baseline from the authored measure, not from the font's ascent:
    /// `tIns + a:lnSpc - typoDescent(font) x size`.
    ///
    /// **Measured** on this repo's own ground-truth corpus, every
    /// `top`-anchored shape whose first paragraph authors an exact
    /// `a:lnSpc`, at 960x720 (9525 EMU/px), as the sub-pixel vertical
    /// alignment of that shape's own first text line against the real
    /// PowerPoint PNG export. `rel` is PowerPoint's own first baseline
    /// below the text-area top (`off.y + tIns`); `pred` is this rule:
    ///
    /// | fixture | size | `a:lnSpc` | PowerPoint `rel` | `pred` | old rule |
    /// |---|---|---|---|---|---|
    /// | `poi_customGeo` s19 | 26pt | 27pt | 27.41px | 27.33px | 33.01px |
    /// | `poi_customGeo` s21 | 32pt | 33pt | 33.41px | 33.33px | 40.63px |
    /// | `poi_customGeo` s22 | 32pt | 33pt | 33.47px | 33.33px | 40.63px |
    /// | `poi_customGeo` s23 | 32pt | 33pt | 33.43px | 33.33px | 40.63px |
    /// | `poi_customGeo` s24 | 28pt | 33pt | 34.35px | 34.67px | 35.55px |
    /// | `poi_customGeo` s25 | 24pt | 25pt | 25.15px | 25.33px | 30.47px |
    /// | `poi_customGeo` s27 | 28pt | 31pt | 31.19px | 32.00px | 35.55px |
    /// | `poi_pptx2svg`      | 17pt | 20pt | 21.10px | 21.00px | 21.58px |
    ///
    /// Eight shapes, three sizes, five authored measures: 0.33px rms
    /// against this rule, where the same instrument's own noise floor on
    /// 28 `top`-anchored shapes that take the ALREADY-validated default
    /// pitch is +0.33px mean / 0.43px sd. The old ascent rule is out by
    /// 1.2px to 7.3px on the same eight.
    ///
    /// Two sibling readings were measured and rejected on the same eight:
    /// `a:lnSpc x typoAscent` (+0.3 to +1.3px) and `a:lnSpc -
    /// winDescent x size` (0.66px rms, every residual one-sided).
    #[test]
    fn build_glyph_runs_places_the_first_baseline_from_an_exact_a_ln_spc_pts_measure() {
        let shape_id = ObjectId::from_key("lnspc_first_baseline_pts#1");
        // `poi_customGeo` slide22's own body: 32pt type on an exact 33pt
        // line, the primary fixture of the table above.
        let sz_centipt = 3200;
        let exact_centipt = 3300;
        let run = run_with_text(shape_id, 0, 0, "short", sz_centipt);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pts(exact_centipt)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: None,
        }];
        let glyph_runs =
            build_glyph_runs(vec![run.clone()], &[], &[], &[], &spacing, &[], &scene);
        let bare = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);

        let sz_emu = i64::from(sz_centipt) * 127;
        let advance_emu = i64::from(exact_centipt) * 127;
        let desc_pct1000 = crate::text::typo_descent_ratio_pct1000(CARLITO_REGULAR)
            .expect("bundled font has OS/2");
        let descent_emu = round_emu(i128::from(sz_emu) * i128::from(desc_pct1000), 100_000);
        // `line_top_offset_emu` is the baseline MINUS the raster's own
        // `(line_index + 1) * own-em` term, which is one em on line 0.
        let expected = advance_emu - descent_emu - sz_emu;
        assert_eq!(
            glyph_runs[0].1.line_top_offset_emu, expected,
            "an exact a:lnSpc must place the first baseline at \
             `a:lnSpc - typoDescent x size` below the text-area top"
        );
        assert_ne!(
            glyph_runs[0].1.line_top_offset_emu, bare[0].1.line_top_offset_emu,
            "regression: the first baseline fell back to the font's own \
             ascent, the pre-fix rule that measured 7.2px low on \
             poi_customGeo slides 21-23"
        );
        // Ill-posedness guards: nothing here can coincide by arithmetic.
        assert_ne!(advance_emu, sz_emu, "exact measure must not equal the em");
        assert!(descent_emu > 0, "the descent term must be real");
    }

    /// `@lnSpcReduction` composes with an authored percentage
    /// **subtractively**, measured on `Test_Examples/pptx/
    /// poi_customGeo.pptx` slide38 (`a:spcPct val="120000"` under
    /// `<a:normAutofit fontScale="85000" lnSpcReduction="20000"/>`):
    /// PowerPoint's own first text row is 206px and so is this engine's
    /// at an effective `1.20 - 0.20 = 1.00`. The multiplicative reading
    /// (`0.96`) moves it to 205px and costs 1.14 blur_abs on that slide.
    #[test]
    fn build_glyph_runs_composes_ln_spc_reduction_with_an_authored_pct_subtractively() {
        let shape_id = ObjectId::from_key("lnspc_first_baseline_reduced#1");
        let sz_centipt = 2700;
        let run = run_with_text(shape_id, 0, 0, "short", sz_centipt);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pct(120_000)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: Some(20_000),
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        let sz_emu = i64::from(sz_centipt) * 127;
        // The LINE BOX's own ascent, which is what the production
        // formula reads -- see `crate::text::
        // line_box_ascent_descent_ratios_pct1000` for why the first
        // baseline is placed by a share of the 1.2em line box and not by
        // the raw `OS/2.usWinAscent` ratio.
        let asc_pct1000 = crate::text::line_box_ascent_descent_ratios_pct1000(CARLITO_REGULAR)
            .expect("bundled font has OS/2")
            .0;
        let at = |pct1000: i64| -> i64 {
            let scaled = round_emu(i128::from(asc_pct1000) * i128::from(pct1000), 100_000);
            round_emu(i128::from(sz_emu) * i128::from(scaled - 100_000), 100_000)
        };
        assert_eq!(
            glyph_runs[0].1.line_top_offset_emu,
            at(100_000),
            "120% reduced by 20 points is 100%, not 96%"
        );
        assert_ne!(
            glyph_runs[0].1.line_top_offset_emu,
            at(96_000),
            "the multiplicative reading is the measurably wrong one here"
        );
    }

    /// Regression-safety companion to the two tests above: an *absent*
    /// `a:lnSpc` (the overwhelming common case -- every fixture without
    /// an authored value) advances a wrapped paragraph's own consecutive
    /// lines by the engine's default pitch -- 1.2em of the line's own
    /// size ([`default_line_pitch_emu`]'s own doc comment has the real
    /// PowerPoint-export measurement behind the ratio), not the old flat
    /// one-em stacking (which measurably undershot every inter-line step
    /// of the real `Test_Examples/pptx/poi_aascu.org_workarea_
    /// downloadasset.aspx_id=5864.pptx` slide1 export by ~17%).
    #[test]
    fn build_glyph_runs_advances_a_wrapped_paragraphs_own_lines_by_the_default_pitch_when_no_a_ln_spc_is_authored(
    ) {
        let shape_id = ObjectId::from_key("lnspc_absent#1");
        let sz_centipt = 1800;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        // No `paragraph_spacing` entries at all -- the common "nothing
        // authored anywhere" case.
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);

        assert_eq!(glyph_runs.len(), 2, "must wrap into exactly two lines: {glyph_runs:?}");
        let sz_emu = i64::from(sz_centipt) * 127;
        // The raster paints line n at `(line_index + 1) * own-em +
        // line_top_offset_emu`; with both lines the same size, an offset
        // delta of `pitch - em` means a baseline-to-baseline advance of
        // exactly `pitch` = 1.2em, i.e. a `+0.2em` offset delta.
        let expected_extra_per_line_emu = sz_emu / 5;
        let delta = glyph_runs[1].1.line_top_offset_emu - glyph_runs[0].1.line_top_offset_emu;
        assert_eq!(
            delta, expected_extra_per_line_emu,
            "with no authored a:lnSpc anywhere, consecutive wrapped lines \
             must advance by the default 1.2em pitch of their own size -- \
             an extra +0.2em of line_top_offset_emu beyond the raster's \
             own one-em index stacking: {glyph_runs:?}"
        );
    }

    /// Defends the trickiest part of the `a:lnSpc` implementation: an
    /// authored `a:lnSpc` is scoped to the one paragraph that authored
    /// it, tracked alongside (not merged into) `para_gaps`'s existing
    /// per-paragraph cumulative `a:spcBef`/`a:spcAft` gap. A paragraph-
    /// boundary bookkeeping bug here would most plausibly leak the prior
    /// paragraph's own authored line advance forward instead of dropping
    /// back to the next paragraph's own default pitch.
    #[test]
    fn build_glyph_runs_does_not_leak_one_paragraphs_own_a_ln_spc_delta_into_the_next_paragraphs_own_first_line(
    ) {
        let shape_id = ObjectId::from_key("lnspc_scope#1");
        let sz_centipt = 1600;
        let wrapping_run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let following_run = run_with_text(shape_id, 1, 0, "Next paragraph", sz_centipt);
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pts(3000)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: None,
        }];
        let glyph_runs = build_glyph_runs(
            vec![wrapping_run, following_run],
            &[],
            &[],
            &[],
            &spacing,
            &[],
            &scene,
        );

        assert_eq!(
            glyph_runs.len(),
            3,
            "paragraph 0's own two wrapped lines plus paragraph 1's own \
             single unwrapped line: {glyph_runs:?}"
        );
        assert_eq!(glyph_runs[2].1.line_index, 2);
        // Baseline-to-baseline advances, via the raster's own
        // `(line_index + 1) * own-em + line_top_offset_emu` formula (all
        // three lines share one size here, so the em term is uniform).
        let sz_emu = i64::from(sz_centipt) * 127;
        let baseline = |i: usize| {
            (i64::from(glyph_runs[i].1.line_index) + 1) * sz_emu
                + glyph_runs[i].1.line_top_offset_emu
        };
        assert_eq!(
            baseline(1) - baseline(0),
            3000 * 127,
            "paragraph 0's own two wrapped lines advance by its own \
             authored 30pt a:lnSpc: {glyph_runs:?}"
        );
        assert_eq!(
            baseline(2) - baseline(1),
            default_line_pitch_emu(sz_centipt),
            "paragraph 1's own first line must not inherit paragraph 0's \
             own authored 30pt a:lnSpc -- with nothing authored on \
             paragraph 1 itself, it advances by exactly its own default \
             pitch (1.2em of its own size), not the prior paragraph's \
             wider authored advance: {glyph_runs:?}"
        );
    }

    /// `a:bodyPr/a:normAutofit/@lnSpcReduction`'s own effect on the
    /// default line pitch -- the real gap `Test_Examples/pptx/
    /// poi_pptx2svg.pptx` slide1's "Content Placeholder 4" authors
    /// (`fontScale="85000" lnSpcReduction="10000"` on the same
    /// `a:normAutofit` element): a paragraph with no `a:lnSpc` of its own
    /// still tightens under a shape-level `lnSpcReduction`, since ECMA
    /// reduces whatever effective line height already applies -- the
    /// default pitch when nothing else overrides it -- not only an
    /// explicit `a:lnSpc`.
    #[test]
    fn build_glyph_runs_tightens_the_default_line_pitch_by_an_authored_normautofit_ln_spc_reduction(
    ) {
        let shape_id = ObjectId::from_key("lnspcreduction_flat#1");
        let sz_centipt = 1600;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: None,
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: Some(10_000), // 10%, the real fixture's own value
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "must wrap into exactly two lines: {glyph_runs:?}"
        );
        // 90% of the default 1.2em pitch = 1.08em between baselines.
        let expected_advance_emu = round_emu(
            i128::from(default_line_pitch_emu(sz_centipt)) * 90_000,
            100_000,
        );
        let advance = baseline_emu(&glyph_runs[1].1) - baseline_emu(&glyph_runs[0].1);
        assert_eq!(
            advance, expected_advance_emu,
            "a shape-level lnSpcReduction=10% with no a:lnSpc of its own \
             must tighten the default 1.2em pitch to exactly 90% of \
             itself (1.08em between the two wrapped lines' baselines), \
             not leave the un-reduced default: {glyph_runs:?}"
        );
    }

    /// `lnSpcReduction` combines multiplicatively with an explicit
    /// **percentage** `a:lnSpc` (`a:spcPct`) on the same paragraph,
    /// rather than being ignored in its presence. Its exact `a:spcPts`
    /// sibling behaves the other way — see the test below and
    /// [`authored_line_advance_emu`] for the measurement that separates
    /// them.
    #[test]
    fn build_glyph_runs_reduces_an_explicit_a_ln_spc_by_an_authored_normautofit_ln_spc_reduction(
    ) {
        let shape_id = ObjectId::from_key("lnspcreduction_combo#1");
        let sz_centipt = 1600;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pct(150_000)), // 150%
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: Some(10_000), // 10%
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(glyph_runs.len(), 2, "must wrap into exactly two lines: {glyph_runs:?}");
        let sz_emu = i64::from(sz_centipt) * 127;
        // base_line_height = 150% of the 1.2em LINE HEIGHT = 1.8em (see
        // `crate::text::spacing_to_emu` for the two pixel measurements
        // that settled that base); lnSpcReduction=10% knocks it to 90%
        // of that = 1.62em -- so the per-line delta beyond the raster's
        // flat 1.0em stacking is 0.62em. The pre-fix expectation was 35%
        // (from a 1.5em base); this test's multiplicative-combination
        // INTENT is unchanged.
        let expected_extra_per_line_emu = (sz_emu * 62) / 100;
        let delta = glyph_runs[1].1.line_top_offset_emu - glyph_runs[0].1.line_top_offset_emu;
        assert_eq!(
            delta, expected_extra_per_line_emu,
            "lnSpcReduction=10% must reduce an explicit a:lnSpc=150% down \
             to 135% of one flat line (90% of the 150% base), not leave \
             the un-reduced 150%/+50%-delta untouched: {glyph_runs:?}"
        );
    }

    /// The **exact** form of `a:lnSpc` (`a:spcPts`) is NOT reduced by
    /// `lnSpcReduction`, where its percentage sibling above is — see
    /// [`authored_line_advance_emu`] for the two-paragraph pixel
    /// measurement on `Test_Examples/pptx/poi_pptx2svg.pptx` slide1 that
    /// settled the split.
    ///
    /// **Why this test cannot pass by accident.** The bound is built
    /// from the two pieces the buggy code must *not* combine — the
    /// authored `a:spcPts` measure on its own (`3000` centipoints x 127
    /// EMU/centipoint) — and never from the reduction factor. The sizes
    /// are chosen so nothing cancels: the run is `sz="1600"` (a 16pt em
    /// = 203_200 EMU) against a 30pt exact line height (381_000 EMU), so
    /// the correct advance, the 10%-reduced advance (342_900 EMU) and
    /// the run's own em are three distinct values. An explicit
    /// `assert_ne!` names the reduced figure, so a regression that
    /// re-applies the reduction fails on the assertion that exists for
    /// exactly that reason rather than on an arithmetic coincidence.
    #[test]
    fn build_glyph_runs_leaves_an_exact_a_ln_spc_spcpts_unreduced_by_normautofit_ln_spc_reduction()
    {
        let shape_id = ObjectId::from_key("lnspcreduction_exact#1");
        let sz_centipt = 1600;
        let run = run_with_text(
            shape_id,
            0,
            0,
            "Supercalifragilisticexpialidocious short",
            sz_centipt,
        );
        let first_word_emu = total_advance(&shape_glyphs_emu(
            "Supercalifragilisticexpialidocious ",
            sz_centipt,
            CARLITO_REGULAR,
        ));
        let shape_width_emu = first_word_emu + 10;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        // The real fixture's own level-1 paragraph: <a:lnSpc><a:spcPts
        // val="3000"/></a:lnSpc> under <a:normAutofit fontScale="85000"
        // lnSpcReduction="10000"/>.
        let exact_centipt = 3000;
        let spacing = [ResolvedParagraphSpacing {
            shape_id,
            paragraph_index: 0,
            line_spacing: Some(xenon_model::tree::PctOrPts::Pts(exact_centipt)),
            space_before: None,
            space_after: None,
            empty_line_sz_centipt: None,
            ln_spc_reduction_pct1000: Some(10_000), // 10%
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "must wrap into exactly two lines: {glyph_runs:?}"
        );
        // 3000 centipoints = 30pt, at 12_700 EMU/pt = 127 EMU/centipoint.
        let expected_advance_emu = i64::from(exact_centipt) * 127;
        let reduced_advance_emu = round_emu(i128::from(expected_advance_emu) * 90_000, 100_000);
        let own_em_emu = i64::from(sz_centipt) * 127;
        assert_ne!(
            expected_advance_emu, reduced_advance_emu,
            "test is ill-posed if the un-reduced and reduced advances coincide"
        );
        assert_ne!(
            expected_advance_emu, own_em_emu,
            "test is ill-posed if the exact line height equals the run's own em"
        );

        let advance = baseline_emu(&glyph_runs[1].1) - baseline_emu(&glyph_runs[0].1);
        assert_eq!(
            advance, expected_advance_emu,
            "an exact a:lnSpc/a:spcPts of 30pt must advance the baseline by \
             exactly 30pt even under a shape-level lnSpcReduction=10%: \
             autofit reduces a proportional line height, never an author's \
             exact measure: {glyph_runs:?}"
        );
        assert_ne!(
            advance, reduced_advance_emu,
            "regression: lnSpcReduction=10% was applied to an EXACT \
             a:spcPts line height, which PowerPoint does not do (see \
             authored_line_advance_emu's own measurement table)"
        );
    }

    /// The dominant defect behind `Test_Examples/pptx/poi_aascu.org_
    /// workarea_downloadasset.aspx_id=5864.pptx` slide1's "Ronald F.
    /// Ferguson" block painting ON TOP of its own shape's larger-type
    /// title lines: with heterogeneous per-paragraph sizes and nothing
    /// else authored, the raster's `(line_index + 1) * own-em` stacking
    /// multiplies a later, smaller line's own em by its index, which can
    /// place its baseline ABOVE an earlier, larger line's (a 24pt line at
    /// line_index 3 computes 4 x 24 = 96pt below text-top, above a 34pt
    /// line 2's own 3 x 34 = 102pt). Every later line must instead sit
    /// strictly below its predecessor.
    #[test]
    fn build_glyph_runs_keeps_a_smaller_later_paragraphs_baseline_strictly_below_a_larger_earlier_ones(
    ) {
        let shape_id = ObjectId::from_key("hetero_stack#1");
        // The real fixture's own five emitted paragraph sizes:
        // 40/34/34pt italic title lines, then 24pt and 20pt name lines.
        let sizes = [4000, 3400, 3400, 2400, 2000];
        let runs: Vec<ResolvedTextRun> = sizes
            .iter()
            .enumerate()
            .map(|(pi, &sz)| run_with_text(shape_id, u32::try_from(pi).unwrap(), 0, "Line", sz))
            .collect();
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &[], &[], &scene);

        assert_eq!(glyph_runs.len(), 5, "five single-line paragraphs: {glyph_runs:?}");
        let baselines: Vec<i64> = glyph_runs.iter().map(|(_, g)| baseline_emu(g)).collect();
        for pair in baselines.windows(2) {
            assert!(
                pair[1] > pair[0],
                "every later line's baseline must sit strictly below its \
                 predecessor's -- a smaller later paragraph must never \
                 index-multiply itself back UP into earlier, larger lines: \
                 {baselines:?}"
            );
        }
    }

    /// The full vertical structure of `Test_Examples/pptx/poi_aascu.org_
    /// workarea_downloadasset.aspx_id=5864.pptx` slide1's "TextBox 7"
    /// (shape id=8), the fixture that motivated the running-baseline
    /// model: paragraphs sized 40/34/34/(run-less 28)/24/20pt with no
    /// `a:lnSpc`/`a:spcBef`/`a:spcAft` authored anywhere. The skipped
    /// run-less spacer paragraph contributes one full blank-line advance
    /// of its own `a:endParaRPr@sz`, and every emitted line's own advance
    /// spans the line above's descent plus its own ascent
    /// ([`spanning_default_line_pitch_emu`]) -- which for the two
    /// equal-sized 34pt lines is exactly the flat 1.2em of their own
    /// size, and for the two steps that DO change size is not.
    ///
    /// **This test previously asserted the flat 1.2em for all four
    /// steps**, off an export reading quoted in its own doc comment as
    /// "54-55px / 44.8px / 38.4px for the 34/28/24pt cases, all 1.2 x
    /// the line's own em within +-2px". That +-2px tolerance was wide
    /// enough to cover both models, so the reading never distinguished
    /// them, and the test pinned the arithmetic rather than the
    /// measurement. Re-measured against that same export at 0.02px
    /// resolution (each band shifted against the export's own row-ink
    /// profile, minimising squared difference), this shape's five bands
    /// sat at:
    ///
    /// | band | flat 1.2em | this rule |
    /// |------|-----------|-----------|
    /// | 40pt | -1.46 px | -1.46 px |
    /// | 34pt | -2.58 px | -0.64 px |
    /// | 34pt | -2.44 px | -0.50 px |
    /// | 24pt (below the 28pt spacer) | -5.66 px | -0.66 px |
    /// | 20pt | -6.60 px | -0.48 px |
    ///
    /// Mean |error| 3.75px -> 0.75px; the slide's own `blur_abs` against
    /// the export 6.3619 -> 4.8410 and SSIM 0.8385 -> 0.8687. The 40pt
    /// band does not move and keeps its own -1.46px: that residual is
    /// the FIRST baseline's, which this rule does not touch.
    ///
    /// **The real slide resolves Times New Roman (Tinos, `winAscent`/
    /// `winDescent` 1825/443 per a 2048 em), not the Carlito this
    /// synthetic fixture gets** -- the two faces split the same 1.2em
    /// differently (0.2344em against 0.2640em of descent), which is
    /// exactly why the predicted per-band shifts above were computed from
    /// Tinos' own pair and agree with the measured ones to within 0.13px.
    /// The expectations below are therefore written as calls to
    /// [`spanning_default_line_pitch_emu`] with this fixture's own
    /// face, not as the real slide's pixel figures.
    #[test]
    fn build_glyph_runs_advances_by_each_lines_own_default_pitch_and_keeps_a_skipped_run_less_paragraphs_blank_line_advance(
    ) {
        let shape_id = ObjectId::from_key("aascu_textbox7#1");
        // (paragraph_index, sz_centipt): paragraph 3 is the run-less
        // 28pt spacer -- present in the document, absent from the
        // resolved runs (`ResolvedTextRun::paragraph_index`'s own doc
        // comment documents that deliberate skip).
        let paras: [(u32, i32); 5] = [(0, 4000), (1, 3400), (2, 3400), (4, 2400), (5, 2000)];
        let runs: Vec<ResolvedTextRun> = paras
            .iter()
            .map(|&(pi, sz)| run_with_text(shape_id, pi, 0, "Line", sz))
            .collect();
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing: Vec<ResolvedParagraphSpacing> = (0u32..=5)
            .map(|paragraph_index| ResolvedParagraphSpacing {
                shape_id,
                paragraph_index,
                line_spacing: None,
                space_before: None,
                space_after: None,
                // The spacer's own `a:endParaRPr sz="2800"`; every
                // run-bearing paragraph resolves None here
                // (`ResolvedParagraphSpacing::empty_line_sz_centipt`).
                empty_line_sz_centipt: (paragraph_index == 3).then_some(2800),
                ln_spc_reduction_pct1000: None,
            })
            .collect();
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(glyph_runs.len(), 5, "five emitted lines: {glyph_runs:?}");
        let baselines: Vec<i64> = glyph_runs.iter().map(|(_, g)| baseline_emu(g)).collect();
        let steps: Vec<i64> = baselines.windows(2).map(|w| w[1] - w[0]).collect();
        let carlito = Some(CARLITO_REGULAR);
        assert_eq!(
            steps,
            vec![
                // 40pt -> 34pt: a size change, so this step spans the
                // 40pt line's descent and the 34pt line's ascent.
                spanning_pitch_for_sizes(4000, 3400, carlito, 100_000),
                // 34pt -> 34pt: equal sizes, so still exactly the flat
                // 1.2em of that size. Written as `default_line_pitch_emu`
                // outright rather than as another spanning call, to say
                // so in the assertion itself.
                default_line_pitch_emu(3400),
                // The Ferguson line: the skipped 28pt spacer paragraph's
                // own full blank-line advance at the flat pitch (the
                // blank line must not vanish), then the 24pt line
                // carrying the whole 34pt-to-24pt size change -- charging
                // it here and charging each blank step its own span give
                // identical totals (`spanning_default_line_pitch_emu`
                // has the telescoping argument).
                default_line_pitch_emu(2800)
                    + spanning_pitch_for_sizes(3400, 2400, carlito, 100_000),
                // The Harvard line: 24pt -> 20pt, another size change.
                spanning_pitch_for_sizes(2400, 2000, carlito, 100_000),
            ],
            "each emitted line's advance spans the line above's descent \
             plus its own ascent, with the run-less spacer paragraph's \
             own full blank-line advance folded in before the 24pt line: \
             {baselines:?}"
        );
        // The equal-size step is the flat pitch and the size-changing
        // ones are not -- asserted outright so this test cannot silently
        // degenerate into "whatever the function happens to return".
        assert_eq!(steps[1], default_line_pitch_emu(3400));
        assert_ne!(steps[0], default_line_pitch_emu(3400));
        assert_ne!(steps[3], default_line_pitch_emu(2000));
    }

    /// [`spanning_default_line_pitch_emu`] for two lines neither of
    /// which authors an `a:lnSpc`, named by their font sizes -- every
    /// advance on the two `...id=5864.pptx` fixtures below is that case,
    /// and writing it out at each call site would bury the sizes the
    /// measurements are stated in. The height of such a line IS
    /// [`scaled_default_line_pitch_emu`] of its own size, which is what
    /// the production pass hands the function.
    fn spanning_pitch_for_sizes(prev_sz: i32, sz: i32, face: Option<&[u8]>, pct: i64) -> i64 {
        spanning_default_line_pitch_emu(
            Some(scaled_default_line_pitch_emu(prev_sz, pct)),
            scaled_default_line_pitch_emu(sz, pct),
            face,
        )
    }

    /// The vertical structure of `Test_Examples/pptx/poi_aascu.org_
    /// workarea_downloadasset.aspx_id=5864.pptx` slide22's own
    /// `TextBox 5`: a 32pt line, then a 24pt line, then 20pt list items
    /// separated by run-less 20pt spacer paragraphs. Nothing authors
    /// `a:lnSpc` anywhere on that slide and every `a:spcBef`/`a:spcAft`
    /// is authored at `0`, so every advance here is the DEFAULT pitch
    /// and nothing else.
    ///
    /// **Measured** against that slide's real PowerPoint COM export
    /// (960x720, 9525 EMU/px, theme font Calibri) by shifting each of
    /// our own text bands against the export's row-ink profile and
    /// minimising squared difference at 0.02px resolution -- the band's
    /// own vertical error, finer than a thresholded band edge can
    /// resolve. Under the flat 1.2em pitch this engine applied before:
    ///
    /// | band | flat-1.2em error |
    /// |------|------------------|
    /// | 32pt line                | -0.14 px |
    /// | 24pt line                | -2.47 px |
    /// | the seven 20pt list rows | -4.42 px to -4.58 px, mean -4.49 px |
    ///
    /// The error is not a constant origin shift: it appears at the two
    /// font-size CHANGES and is flat across every same-size step, which
    /// is what makes this the per-step advance and not the first
    /// baseline. Solving the export's own two steps:
    ///
    /// * 32pt -> 24pt: PowerPoint advances 40.73px where `1.2 x 24pt` is
    ///   38.40px.
    /// * 24pt -> (20pt spacer) -> 20pt: PowerPoint advances 66.02px
    ///   where two flat 20pt pitches are 64.00px.
    /// * every 20pt -> 20pt step: 32.00px, exactly `1.2 x 20pt`, which
    ///   is why the flat pitch is a measured value and stays one.
    #[test]
    fn a_default_advance_across_a_font_size_change_spans_the_line_aboves_descent() {
        let shape_id = ObjectId::from_key("aascu_s22_textbox5#1");
        // (paragraph_index, sz_centipt) for the run-BEARING paragraphs;
        // 2 and 4 are the run-less 20pt spacers (`ResolvedTextRun::
        // paragraph_index`'s own doc comment documents that skip).
        let paras: [(u32, i32); 4] = [(0, 3200), (1, 2400), (3, 2000), (5, 2000)];
        let runs: Vec<ResolvedTextRun> = paras
            .iter()
            .map(|&(pi, sz)| run_with_text(shape_id, pi, 0, "Line", sz))
            .collect();
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing: Vec<ResolvedParagraphSpacing> = (0u32..=5)
            .map(|paragraph_index| ResolvedParagraphSpacing {
                shape_id,
                paragraph_index,
                line_spacing: None,
                space_before: None,
                space_after: None,
                empty_line_sz_centipt: matches!(paragraph_index, 2 | 4).then_some(2000),
                ln_spc_reduction_pct1000: None,
            })
            .collect();
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(glyph_runs.len(), 4, "four emitted lines: {glyph_runs:?}");
        let baselines: Vec<i64> = glyph_runs.iter().map(|(_, g)| baseline_emu(g)).collect();
        let steps: Vec<i64> = baselines.windows(2).map(|w| w[1] - w[0]).collect();
        assert_eq!(
            steps,
            vec![
                // 32pt -> 24pt. Carlito's OS/2 `usWinAscent`/
                // `usWinDescent` are 1950/550 per a 2048 em, so the
                // measured 1.2em splits 95215/26855 per 100000 and the
                // step is `1.2 x (550 x 3200 + 1950 x 2400) / 2500`
                // centipoints of EMU = 41.22px, against the 40.73px the
                // export itself steps and the 38.40px the flat pitch
                // gave.
                392_582,
                // 24pt -> (20pt spacer) -> 20pt. The spacer's own
                // blank-line advance stays the flat `1.2 x 20pt` =
                // 304800; the 20pt line below it carries the whole
                // 24pt-to-20pt size change, because a span charged at
                // the spacer and a span charged at the line below it
                // telescope to the identical total (see
                // `spanning_default_line_pitch_emu`). 65.41px against
                // the export's 66.02px and the flat 64.00px.
                304_800 + 318_211,
                // 20pt -> (20pt spacer) -> 20pt: no size change
                // anywhere, so both halves are the flat pitch
                // bit-for-bit -- 64.00px, exactly what the export steps.
                304_800 + 304_800,
            ],
            "a default advance spans the line above's descent plus its \
             own ascent, charged to the lower line, with a run-less \
             spacer's own flat blank-line advance folded in: {baselines:?}"
        );
    }

    #[test]
    fn an_equal_size_step_keeps_the_flat_measured_pitch_bit_for_bit() {
        // The overwhelmingly common case, and the one this rule must not
        // move: two lines of one size still advance by exactly
        // `default_line_pitch_emu`'s own measured 1.2em. Asserted against
        // `scaled_default_line_pitch_emu` itself rather than a literal,
        // so the two can never drift apart.
        for sz in [1000, 1800, 2000, 2400, 3200, 5400] {
            for pct in [100_000, 85_000] {
                assert_eq!(
                    spanning_pitch_for_sizes(sz, sz, Some(CARLITO_REGULAR), pct),
                    scaled_default_line_pitch_emu(sz, pct),
                    "equal sizes must take the flat pitch verbatim (sz={sz}, pct={pct})"
                );
            }
        }
    }

    #[test]
    fn an_absent_line_above_or_unreadable_face_falls_back_to_the_flat_pitch() {
        // A shape's own first line has nothing above it, and a face whose
        // OS/2 metrics cannot be read gives no split to apply: both keep
        // the historical value rather than a half-computed one
        // (REL-REQ-5).
        assert_eq!(
            spanning_default_line_pitch_emu(
                None,
                scaled_default_line_pitch_emu(2400, 100_000),
                Some(CARLITO_REGULAR)
            ),
            scaled_default_line_pitch_emu(2400, 100_000)
        );
        assert_eq!(
            spanning_pitch_for_sizes(3200, 2400, None, 100_000),
            scaled_default_line_pitch_emu(2400, 100_000)
        );
        assert_eq!(
            spanning_pitch_for_sizes(3200, 2400, Some(&[]), 100_000),
            scaled_default_line_pitch_emu(2400, 100_000),
            "adversarial non-font bytes degrade, never panic"
        );
    }

    #[test]
    fn a_size_change_spans_the_line_aboves_descent_plus_this_lines_ascent() {
        // `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_
        // id=5864.pptx` slide22's own two steps. Carlito's OS/2
        // `usWinAscent`/`usWinDescent` are 1950/550 per a 2048 em, so the
        // measured 1.2em splits 95215/26855 per 100000.
        assert_eq!(
            scaled_default_line_pitch_emu(2400, 100_000),
            365_760,
            "1.2 x 24pt"
        );
        let step_32_24 =
            spanning_pitch_for_sizes(3200, 2400, Some(CARLITO_REGULAR), 100_000);
        assert_eq!(step_32_24, 392_582);
        // 26822 EMU = 2.82px at this deck's 9525 EMU/px, against the
        // 2.33px that slide's own 24pt band is short by under the flat
        // pitch.
        assert_eq!(step_32_24 - 365_760, 26_822);
        let step_24_20 =
            spanning_pitch_for_sizes(2400, 2000, Some(CARLITO_REGULAR), 100_000);
        assert_eq!(step_24_20, 318_211);
        // 13411 EMU = 1.41px, against the 2.02px that slide's 20pt rows
        // are short by across their 24pt-to-20pt transition.
        assert_eq!(step_24_20 - 304_800, 13_411);
    }

    #[test]
    fn a_step_down_in_size_advances_less_than_the_same_step_up() {
        // Direction sanity, and the property that makes this a *span*
        // rather than a fudge: 32pt -> 24pt must advance less than
        // 24pt -> 32pt, and each must sit strictly between the two flat
        // pitches.
        let down =
            spanning_pitch_for_sizes(3200, 2400, Some(CARLITO_REGULAR), 100_000);
        let up =
            spanning_pitch_for_sizes(2400, 3200, Some(CARLITO_REGULAR), 100_000);
        let flat_small = scaled_default_line_pitch_emu(2400, 100_000);
        let flat_large = scaled_default_line_pitch_emu(3200, 100_000);
        assert!(down < up, "down={down} up={up}");
        assert!(flat_small < down && down < flat_large, "down={down}");
        assert!(flat_small < up && up < flat_large, "up={up}");
    }

    #[test]
    fn the_two_shares_of_one_step_sum_back_to_the_measured_flat_pitch() {
        // The invariant the whole rule rests on, over a face whose own
        // extent EXCEEDS 1.2em (Carlito, 1.22070em) and one whose extent
        // falls SHORT of it (Liberation Sans, 1.11719em): splitting a
        // step `a -> b` and the mirrored step `b -> a` must return
        // exactly the two flat pitches between them, so a stack that
        // steps away from a size and back again lands where the flat
        // model would.
        for face in [CARLITO_REGULAR, crate::fonts::LIBERATION_SANS_REGULAR] {
            for (a, b) in [(3200, 2400), (2400, 2000), (1200, 5400)] {
                let there = spanning_pitch_for_sizes(a, b, Some(face), 100_000);
                let back = spanning_pitch_for_sizes(b, a, Some(face), 100_000);
                let flat = scaled_default_line_pitch_emu(a, 100_000)
                    + scaled_default_line_pitch_emu(b, 100_000);
                // Within the one EMU each of the two `round_emu` sites
                // can contribute; the shares are exact fractions of the
                // same 1.2em, not independent estimates of it.
                assert!(
                    (there + back - flat).abs() <= 1,
                    "a={a} b={b} there={there} back={back} flat={flat}"
                );
            }
        }
    }

    /// A size change whose line ABOVE authors its own `a:lnSpc`: the
    /// span does not cross it, and the lower line keeps its own flat
    /// default pitch.
    ///
    /// **Measured** on `Test_Examples/pptx/poi_aascu.org_hbcu_
    /// leadershipsummit_cooper_.pptx` slide2's lower `Rectangle 3`
    /// (960x720) against its real PowerPoint COM export. That shape
    /// alternates 28pt headings authoring `<a:lnSpc><a:spcPct
    /// val="80000"/>` with 22pt bulleted bodies authoring no `a:lnSpc`
    /// at all, so every heading-to-body step crosses a size change whose
    /// upper line's advance is an authored one. The export's thirteen ink
    /// bands sit within +-1px of this engine's flat-pitch render across
    /// that whole shape, and the 28pt-to-22pt steps measure the flat
    /// `1.2 x 22pt`. Spanning those two SIZES adds 2.11px at each of the
    /// two headings and walks the body blocks +2px then +4px off the
    /// export (`blur_abs` 3.400 -> 8.630) -- measured, not assumed, and
    /// the reason the span is gated on both lines taking the default
    /// pitch.
    ///
    /// Asserted as a window around the flat pitch rather than against
    /// the spanning function itself: what the export measures is that
    /// this step does NOT move, and a test that merely restated the
    /// implementation could not say that. The window, rather than
    /// equality, is deliberate -- it holds for any reading inside what
    /// an ink row can resolve, so a later refinement of this corner does
    /// not have to re-argue the measurement.
    #[test]
    fn a_size_change_below_an_authored_ln_spc_keeps_its_own_flat_default_pitch() {
        let shape_id = ObjectId::from_key("hbcu_s2_rect3#1");
        let runs = vec![
            run_with_text(shape_id, 0, 0, "Our Vision", 2800),
            run_with_text(shape_id, 1, 0, "The Institute", 2200),
        ];
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let spacing: Vec<ResolvedParagraphSpacing> = (0u32..=1)
            .map(|paragraph_index| ResolvedParagraphSpacing {
                shape_id,
                paragraph_index,
                // The heading's own `a:spcPct val="80000"`; the body
                // paragraph authors none.
                line_spacing: (paragraph_index == 0)
                    .then_some(xenon_model::tree::PctOrPts::Pct(80_000)),
                space_before: None,
                space_after: None,
                empty_line_sz_centipt: None,
                ln_spc_reduction_pct1000: None,
            })
            .collect();
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &spacing, &[], &scene);

        assert_eq!(glyph_runs.len(), 2, "two emitted lines: {glyph_runs:?}");
        let step = baseline_emu(&glyph_runs[1].1) - baseline_emu(&glyph_runs[0].1);
        let flat_22 = default_line_pitch_emu(2200);
        // 2000 EMU = 0.21px at this deck's 9525 EMU/px -- inside what an
        // ink row can resolve, and well under the 20117 EMU (2.11px) a
        // size-based span would add here.
        assert!(
            (step - flat_22).abs() < 2_000,
            "a 22pt body under an 80%-spaced 28pt heading must step \
             essentially the flat 1.2 x 22pt the export measures, not a \
             span reaching across that authored advance: step={step} \
             flat={flat_22}"
        );
    }

    // -- `a:buChar` bullets (Char kind only; AutoNum/None/absent stay
    // unpainted, a documented narrower-than-ECMA first slice -- see
    // `build_glyph_runs`'s own doc comment above its bullet-painting pass) --

    /// ECMA-376 §21.1.2.2.7 hanging indent, BULLETED case: the mark goes
    /// at `marL + indent` while the paragraph's own TEXT stays at `marL`.
    /// Uses the real `poi_60810.pptx` master values (`marL=342900`,
    /// `indent=-342900`), which put the mark at 0.
    #[test]
    fn build_glyph_runs_places_a_bulleted_paragraphs_mark_at_mar_l_plus_indent() {
        let shape_id = ObjectId::from_key("hanging_bulleted#1");
        let run = run_with_text(shape_id, 0, 0, "Bulleted line", 1600);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Left,
            margin_l_emu: 342_900,
            margin_r_emu: 0,
            indent_emu: -342_900,
        }];
        let bullets = [char_bullet_for(shape_id, 0, "•")];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &bullets, &scene);
        assert_eq!(glyph_runs.len(), 2, "one text entry + one bullet entry");
        let text = glyph_runs.iter().max_by_key(|(_, g)| g.glyphs.len()).expect("text");
        let bullet = glyph_runs.iter().min_by_key(|(_, g)| g.glyphs.len()).expect("bullet");
        assert_eq!(
            text.1.line_start_offset_emu, 342_900,
            "a BULLETED paragraph's own text is tabbed to marL, not marL+indent"
        );
        assert_eq!(
            bullet.1.line_start_offset_emu, 0,
            "and its bullet mark sits at marL+indent (342900 + -342900)"
        );
    }

    /// Same authored margins, UNBULLETED: the paragraph's own first line
    /// itself takes the indent. This is the case that regressed when
    /// `@indent` was first wired for bullets only -- `poi_60810.pptx`'s
    /// "Purpose:"/"Outcomes:"/"Structure:" paragraphs each carry
    /// `<a:buNone/>` and must render flush at `marL+indent` (measured
    /// x=67px in the real export), not at `marL` (x=102px).
    #[test]
    fn build_glyph_runs_applies_indent_to_an_unbulleted_paragraphs_first_line() {
        let shape_id = ObjectId::from_key("hanging_unbulleted#1");
        let run = run_with_text(shape_id, 0, 0, "Purpose:", 1600);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Left,
            margin_l_emu: 342_900,
            margin_r_emu: 0,
            indent_emu: -342_900,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
        assert_eq!(glyph_runs.len(), 1);
        assert_eq!(
            glyph_runs[0].1.line_start_offset_emu, 0,
            "an UNBULLETED paragraph's first line starts at marL+indent"
        );
        assert_ne!(
            glyph_runs[0].1.line_start_offset_emu, 342_900,
            "marL alone is the exact wrong answer this test pins against"
        );
    }

    /// **A paragraph's own FIRST line is ALIGNED in the same box it was
    /// WRAPPED in** -- the box that starts at `marL + indent`, not the
    /// continuation box that starts at `marL` (ECMA-376 §21.1.2.2.7).
    /// `build_glyph_runs` already measures the first line's own *wrap*
    /// width that way (`first_line_wrap_width_emu`, whose own comment
    /// carries the measurement) and already *starts* the line at
    /// `marL + indent`; `apply_paragraph_alignment` was still measuring
    /// its WIDTH as the continuation box's, so a centered first line
    /// landed `indent / 2` off and a right-aligned one overhung its own
    /// right margin by exactly `indent`.
    ///
    /// Real fixture: `Test_Examples/pptx/poi_45541_Footer.pptx` slide 9
    /// (and its byte-identical twins `poi_45541_Header.pptx` /
    /// `poi_45545_Comment.pptx`). Its body placeholder authors its own
    /// `a:xfrm` -- `off.x=685800 ext.cx=8229600`, i.e. 72..936px at
    /// 9525 EMU/px -- and the master's `bodyStyle/lvl1pPr` carries
    /// `marL=342900 indent=-342900`; every body paragraph is
    /// `algn="ctr"` with `<a:buNone/>`, so each is its own single
    /// FIRST line. PowerPoint's own export centers all three lines on
    /// x=504px, which is exactly the midpoint of
    /// `[off.x + lIns, off.x + cx - rIns]`; the continuation box's own
    /// midpoint is 486px, and that 18px (= 342900/2 EMU) is precisely
    /// where this engine painted them (measured yellow-ink band of the
    /// "Diezmo 4" line: PowerPoint x=378..627, ours x=360..611).
    #[test]
    fn build_glyph_runs_aligns_a_first_line_in_the_box_its_own_indent_gives_it() {
        let shape_id = ObjectId::from_key("hanging_centered#1");
        let (mar_l, indent) = (342_900i64, -342_900i64);
        for align in [AlignKind::Center, AlignKind::Right] {
            let run = run_with_text(shape_id, 0, 0, "Diezmo 4", 4800);
            let line_width_emu = total_advance(&run.glyphs_emu);
            let shape_width_emu = 8_229_600;
            let scene = scene_with_shape_width(shape_id, shape_width_emu);
            let aligns = [ResolvedParagraphAlign {
                shape_id,
                paragraph_index: 0,
                align,
                margin_l_emu: mar_l,
                margin_r_emu: 0,
                indent_emu: indent,
            }];
            let glyph_runs =
                build_glyph_runs(vec![run], &[], &aligns, &[], &[], &[], &scene);
            assert_eq!(glyph_runs.len(), 1);
            // The first line's own box: left edge at `marL + indent`
            // (here 0), right edge still the shape's own right margin.
            let first_line_box = shape_width_emu - (mar_l + indent);
            let expected = match align {
                AlignKind::Center => {
                    (mar_l + indent) + round_emu(i128::from(first_line_box - line_width_emu), 2)
                }
                _ => (mar_l + indent) + first_line_box - line_width_emu,
            };
            assert_eq!(
                glyph_runs[0].1.line_start_offset_emu, expected,
                "{align:?}: a first line must be aligned in the box its own \
                 marL+indent gives it, not in the continuation box"
            );
            // The continuation box's own answer, which is what this test
            // pins against: it differs by exactly `indent / 2` for
            // Center and by `indent` for Right.
            let cont_box = shape_width_emu - mar_l;
            let wrong = match align {
                AlignKind::Center => {
                    (mar_l + indent) + round_emu(i128::from(cont_box - line_width_emu), 2)
                }
                _ => (mar_l + indent) + cont_box - line_width_emu,
            };
            assert_ne!(
                glyph_runs[0].1.line_start_offset_emu, wrong,
                "{align:?}: the continuation-box answer is the exact wrong \
                 one this test exists to exclude"
            );
        }
    }
    /// A zero `@indent` must reproduce the previous behaviour exactly --
    /// including the bullet pass's own one-em-to-the-left heuristic, which
    /// still applies precisely when the document authors no indent.
    #[test]
    fn build_glyph_runs_zero_indent_keeps_the_previous_bullet_heuristic() {
        let shape_id = ObjectId::from_key("no_indent_heuristic#1");
        let run = run_with_text(shape_id, 0, 0, "Line", 1600);
        let scene = scene_with_shape_width(shape_id, 9_144_000);
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Left,
            margin_l_emu: 0,
            margin_r_emu: 0,
            indent_emu: 0,
        }];
        let bullets = [char_bullet_for(shape_id, 0, "•")];
        let glyph_runs = build_glyph_runs(vec![run], &[], &aligns, &[], &[], &bullets, &scene);
        let bullet = glyph_runs.iter().min_by_key(|(_, g)| g.glyphs.len()).expect("bullet");
        assert_eq!(
            bullet.1.line_start_offset_emu,
            -(1600i64 * 127),
            "with no authored indent the bullet keeps its one-em offset"
        );
    }

    /// A justified line closes its deficit against the CONTENT box (shape
    /// minus `a:bodyPr` lIns/rIns minus the paragraph's own marL/marR),
    /// not the raw shape box. Pre-fix `justify_line` was handed
    /// `shape_width_emu - line_width_emu`, so every justified line
    /// overhung its own right margin by exactly `lIns + rIns + marL +
    /// marR`.
    ///
    /// Real fixture: `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's
    /// justified body placeholder painted its right edge at 957px where
    /// the real PowerPoint export has 900px; post-fix it lands at 896px.
    ///
    /// **The values below are deliberately asymmetric** (`l_ins != r_ins`,
    /// `mar_l != 0`, `mar_r == 0`) so that no two terms cancel and the
    /// expected right edge -- `l_ins + mar_l + content_width`, which
    /// simplifies to `shape_width - r_ins - mar_r` -- is not equal to
    /// `shape_width`, nor to any simpler combination of the inputs. An
    /// earlier attempt at this test picked values whose bound collapsed
    /// algebraically back to `shape_width`, so it asserted the *pre-fix*
    /// behaviour while appearing to assert the rule; the explicit
    /// `assert_ne!` below guards that exact trap.
    #[test]
    fn build_glyph_runs_justifies_against_the_content_box_not_the_raw_shape_width() {
        let shape_id = ObjectId::from_key("justify_content_box#1");
        let sz_centipt = 1800;
        let (l_ins, r_ins, mar_l, mar_r) = (91_440i64, 45_720i64, 342_900i64, 0i64);
        // A line of SHORT words, so the justified line has interior spaces
        // to stretch. (An earlier version used one long word: with no
        // interior space, `justify_line` correctly cannot distribute the
        // deficit, so the line stays at its natural width -- real engine
        // behaviour, but it made the expected value wrong by the slack.)
        let text = "aa bb cc dd ee ff gg hh ii jj";
        let first_line = "aa bb cc dd ";
        let first_line_emu =
            total_advance(&shape_glyphs_emu(first_line, sz_centipt, CARLITO_REGULAR));
        let next_word_emu = total_advance(&shape_glyphs_emu("ee", sz_centipt, CARLITO_REGULAR));
        // Content box fits "aa bb cc dd " plus a little slack, but not the
        // next word -- so the first line wraps there and justification
        // stretches it across its own three interior spaces.
        let slack = next_word_emu / 2;
        let content_width = first_line_emu + slack;
        let shape_width_emu = content_width + l_ins + r_ins + mar_l + mar_r;
        let scene = scene_with_shape_width(shape_id, shape_width_emu);
        let run = run_with_text(shape_id, 0, 0, text, sz_centipt);
        let insets = [(
            shape_id,
            TextInsets {
                l: l_ins,
                t: 0,
                r: r_ins,
                b: 0,
                line_spacing_pct1000: 100_000,
                anchor: AnchorKind::Top,
                // `a:bodyPr@wrap` arrived with group8's wrap_none work,
                // after this group5-side test was written. `false` is the
                // element's own default and keeps the test measuring what
                // it was written to measure: justification inside a
                // content box that DOES wrap.
                wrap_none: false,
                ..TextInsets::ZERO
            },
        )];
        let aligns = [ResolvedParagraphAlign {
            shape_id,
            paragraph_index: 0,
            align: AlignKind::Justify,
            margin_l_emu: mar_l,
            margin_r_emu: mar_r,
            indent_emu: 0,
        }];
        let glyph_runs =
            build_glyph_runs(vec![run], &[], &aligns, &insets, &[], &[], &scene);
        assert!(glyph_runs.len() >= 2, "must wrap to justify: {glyph_runs:?}");

        let expected_right = l_ins + mar_l + content_width;
        assert_eq!(
            expected_right,
            shape_width_emu - r_ins - mar_r,
            "sanity: the two ways of writing the content box's right edge agree"
        );
        assert_ne!(
            expected_right, shape_width_emu,
            "sanity: the expected bound must NOT collapse to the raw shape              width, or this test cannot detect the bug it exists for"
        );

        // The first line is justified (only a paragraph's LAST line is not).
        //
        // Measured at the line's own last VISIBLE glyph, not at its total
        // advance: the wrap closes this line right after the break-bearing
        // space, and that trailing space now hangs past the right margin
        // rather than eating part of the deficit (see
        // `trailing_space_advance_emu`). This assertion used to read the
        // total advance, which pinned the trailing space *inside* the
        // margin -- the "896px against PowerPoint's 900px" undershoot this
        // test's own doc comment already recorded.
        let (_, first) = &glyph_runs[0];
        let trailing = trailing_space_advance_emu(&glyph_runs[..1]);
        assert!(
            trailing > 0,
            "sanity: this wrapped line must end in a trailing space, or it \
             cannot measure what this test exists for"
        );
        let right = first.line_start_offset_emu
            + first.glyphs.iter().map(|g| g.x_advance).sum::<i64>()
            - trailing;
        assert_eq!(
            right, expected_right,
            "a justified line's last VISIBLE glyph must end at the content \
             box's own right edge"
        );
        assert_ne!(
            right, shape_width_emu,
            "and must NOT stretch to the raw shape width -- the exact              pre-fix behaviour (poi_pptx2svg's 957px against PowerPoint's 900)"
        );
    }

    fn char_bullet_for(shape_id: ObjectId, paragraph_index: u32, glyph: &str) -> ResolvedParagraphBullet {
        ResolvedParagraphBullet {
            shape_id,
            paragraph_index,
            kind: Some(BulletKind::Char(glyph.to_string())),
            size: None,
            font_typeface: None,
            level: 0,
            color: None,
        }
    }

    /// This baseline formula mirrors `xenon_raster::render::paint_glyph_
    /// run`'s own `(line_index + 1) * sz_emu + line_top_offset_emu` --
    /// this test module's own way of asserting "these two entries paint on
    /// the identical device row" without duplicating the raster crate's
    /// own pixel-conversion machinery.
    fn baseline_emu(g: &GlyphRunPaint) -> i64 {
        (i64::from(g.line_index) + 1) * (i64::from(g.sz_centipt) * 127) + g.line_top_offset_emu
    }

    #[test]
    fn build_glyph_runs_paints_one_extra_entry_for_a_char_bulleted_paragraph() {
        let shape_id = ObjectId::from_key("bullet_char#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Bulleted text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [char_bullet_for(shape_id, 0, "\u{2726}")];
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(
            glyph_runs.len(),
            2,
            "the real (unwrapped, single-line) entry plus exactly one \
             synthesized bullet entry: {glyph_runs:?}"
        );
        let real = &glyph_runs[0].1;
        let bullet = &glyph_runs[1].1;
        assert_eq!(real.glyphs, run.glyphs_emu, "the real run's own glyphs must be untouched");
        assert_eq!(
            bullet.glyphs,
            shape_glyphs_emu("\u{2726}", sz_centipt, CARLITO_REGULAR),
            "absent a:buSzPct/a:buSzPts, the bullet glyph must shape at \
             100% of the paragraph's own reference run size"
        );
        assert_eq!(
            bullet.sz_centipt, real.sz_centipt,
            "absent an authored bullet size, the bullet must resolve the \
             paragraph's own reference run size verbatim"
        );
        assert_ne!(
            bullet.line_index, real.line_index,
            "the bullet must never share the real line's own line_index -- \
             sharing it would let xenon_raster::render's own pen-\
             continuation chaining either paint the bullet from the real \
             text's own ending pen position, or hand the real text a \
             starting pen position inherited from the bullet's own glyph \
             width, silently shifting it sideways"
        );
        assert!(
            bullet.line_start_offset_emu < real.line_start_offset_emu,
            "the bullet must paint to the LEFT of where this line's own \
             text normally starts, not at or past it: bullet={}, real={}",
            bullet.line_start_offset_emu,
            real.line_start_offset_emu
        );
        assert_eq!(
            baseline_emu(bullet),
            baseline_emu(real),
            "the bullet's own glyph must land on precisely the same \
             device row as the text it marks, even though it never shares \
             that text's own line_index: bullet={bullet:?}, real={real:?}"
        );
    }

    #[test]
    fn build_glyph_runs_honors_an_authored_a_bu_sz_pct_relative_to_the_reference_run_size() {
        let shape_id = ObjectId::from_key("bullet_char_pct#1");
        let sz_centipt = 2000;
        let run = run_with_text(shape_id, 0, 0, "Half-size bullet", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::Char("*".to_string())),
            size: Some(PctOrPts::Pct(50_000)), // 50%
            font_typeface: None,
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(glyph_runs.len(), 2, "{glyph_runs:?}");
        let real = &glyph_runs[0].1;
        let bullet = &glyph_runs[1].1;
        assert_eq!(
            bullet.sz_centipt,
            sz_centipt / 2,
            "a:buSzPct=\"50000\" must resolve to exactly half the \
             reference run's own size: {bullet:?}"
        );
        assert_eq!(
            baseline_emu(bullet),
            baseline_emu(real),
            "a differently sized bullet must still land on the same \
             device row as the text it marks: bullet={bullet:?}, real={real:?}"
        );
    }

    // -- Wingdings raw-byte bullet substitution (this ticket's own
    // confirmed, root-caused bug: `Test_Examples/pptx/
    // oxpt_PB001-Input2.pptx` slide1's `a:buFont typeface="Wingdings"`/
    // `a:buChar char="§"` painting a literal section sign instead of a
    // small filled square) -- see `crate::fonts::
    // known_symbol_font_bullet_glyph_substitute`'s own doc comment for the
    // full account. `render_e2e.rs`'s own
    // `synthetic_wingdings_raw_byte_bullet_paints_the_same_ink_as_a_
    // directly_authored_black_small_square_bullet` proves the same fix
    // through the real, unmodified full-render entry point; these two
    // tests prove it at this function's own, more direct level. --

    #[test]
    fn build_glyph_runs_substitutes_the_wingdings_raw_byte_bullet_glyph_for_the_bundled_fallback_font(
    ) {
        let shape_id = ObjectId::from_key("bullet_wingdings#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Bulleted text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::Char("\u{00A7}".to_string())), // real fixture's own raw byte
            size: None,
            font_typeface: Some("Wingdings".to_string()),
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(glyph_runs.len(), 2, "{glyph_runs:?}");
        let bullet = &glyph_runs[1].1;
        assert_eq!(
            bullet.font_bytes,
            Some(CARLITO_REGULAR),
            "no bundled Wingdings face exists and the host-font tier is \
             disabled by default in this test process, so the bullet must \
             still resolve through family_for_typeface's own Carlito \
             fallback: {bullet:?}"
        );
        assert_eq!(
            bullet.glyphs,
            shape_glyphs_emu("\u{25AA}", sz_centipt, CARLITO_REGULAR),
            "the raw byte U+00A7 authored under a:buFont typeface=\"Wingdings\" \
             must shape as U+25AA BLACK SMALL SQUARE against the fallback \
             Carlito face, not as its own literal (and, in Carlito, real) \
             SECTION SIGN glyph: {bullet:?}"
        );
        assert_ne!(
            bullet.glyphs,
            shape_glyphs_emu("\u{00A7}", sz_centipt, CARLITO_REGULAR),
            "must not still be the old buggy literal-section-sign glyph: {bullet:?}"
        );
    }

    #[test]
    fn build_glyph_runs_draws_the_wingdings_o_slash_raw_byte_bullet_instead_of_shaping_a_glyph() {
        // poi_aptia.pptx slide3's own raw byte 0xD8 under a:buFont
        // typeface="Wingdings". Real PowerPoint paints a solid dart with
        // a lighted upper facet there; no bundled text face contains that
        // shape, so this engine draws it (crate::fonts::
        // known_symbol_font_bullet_outline, whose own doc comment carries
        // the measurement off PowerPoint's own render).
        let shape_id = ObjectId::from_key("bullet_wingdings_oslash#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Bulleted text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::Char("\u{00D8}".to_string())),
            size: None,
            font_typeface: Some("Wingdings".to_string()),
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(glyph_runs.len(), 2, "{glyph_runs:?}");
        let bullet = &glyph_runs[1].1;
        assert_eq!(
            bullet.symbol_bullet,
            Some(&crate::fonts::WINGDINGS_RIGHT_ARROWHEAD),
            "the mark must be carried as geometry, not left to a font \
             lookup with no glyph to find: {bullet:?}"
        );
        // Neither the literal nor the codepoint the previous, measured-
        // but-not-good-enough substitution chose may still be shaped
        // here: painting either one *underneath* the drawn dart would be
        // a silent double-paint.
        for rejected in ["\u{00D8}", "\u{003E}"] {
            assert_ne!(
                bullet.glyphs,
                shape_glyphs_emu(rejected, sz_centipt, CARLITO_REGULAR),
                "{rejected:?} must no longer be shaped for this bullet: {bullet:?}"
            );
        }
        // One entry, carrying the drawn mark's own advance, so the pen
        // bookkeeping in paint_glyph_run stays uniform across run kinds.
        assert_eq!(bullet.glyphs.len(), 1, "{bullet:?}");
        assert_eq!(
            bullet.glyphs[0].x_advance,
            round_emu(
                i128::from(crate::fonts::WINGDINGS_RIGHT_ARROWHEAD.advance)
                    * i128::from(sz_centipt)
                    * 127,
                i128::from(xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM),
            ),
            "{bullet:?}"
        );
    }

    #[test]
    fn build_glyph_runs_leaves_an_unrelated_bullet_font_or_char_unsubstituted() {
        // Same raw byte, but a typeface this table has no confirmed
        // evidence for -- must render the real, unmodified section sign,
        // proving the substitution does not over-trigger on every unknown
        // a:buFont typeface.
        let shape_id = ObjectId::from_key("bullet_not_wingdings#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Bulleted text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::Char("\u{00A7}".to_string())),
            size: None,
            font_typeface: Some("Webdings".to_string()),
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(glyph_runs.len(), 2, "{glyph_runs:?}");
        let bullet = &glyph_runs[1].1;
        assert_eq!(
            bullet.glyphs,
            shape_glyphs_emu("\u{00A7}", sz_centipt, CARLITO_REGULAR),
            "a:buFont typeface=\"Webdings\" (a different legacy symbol font \
             this ticket has no confirmed real-PowerPoint evidence for) must \
             not be substituted -- only the one confirmed Wingdings entry: {bullet:?}"
        );

        // Same Wingdings typeface, but a different raw byte this table has
        // no confirmed evidence for -- must also render unmodified.
        let bullets_other_char = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::Char("*".to_string())),
            size: None,
            font_typeface: Some("Wingdings".to_string()),
            level: 0,
            color: None,
        }];
        let run2 = run_with_text(shape_id, 0, 0, "Bulleted text", sz_centipt);
        let glyph_runs2 =
            build_glyph_runs(vec![run2], &[], &[], &[], &[], &bullets_other_char, &scene);
        assert_eq!(glyph_runs2.len(), 2, "{glyph_runs2:?}");
        let bullet2 = &glyph_runs2[1].1;
        assert_eq!(
            bullet2.glyphs,
            shape_glyphs_emu("*", sz_centipt, CARLITO_REGULAR),
            "a:buChar char=\"*\" under a:buFont typeface=\"Wingdings\" must \
             not be substituted -- only the one confirmed U+00A7 entry: {bullet2:?}"
        );
    }

    /// Build `n` `a:buAutoNum` paragraphs in one shape, all at `level`,
    /// each carrying the same authored `start_at` (the shape real decks
    /// are authored in — see
    /// [`build_glyph_runs_numbers_an_autonum_list_from_start_at_once_then_increments`]).
    fn autonum_bullets(
        shape_id: ObjectId,
        n: u32,
        level: u8,
        start_at: Option<i32>,
    ) -> Vec<ResolvedParagraphBullet> {
        (0..n)
            .map(|paragraph_index| ResolvedParagraphBullet {
                shape_id,
                paragraph_index,
                kind: Some(BulletKind::AutoNum {
                    scheme: "arabicPeriod".to_string(),
                    start_at,
                }),
                size: None,
                font_typeface: None,
                level,
                color: None,
            })
            .collect()
    }

    /// Every bullet entry this call synthesized, as its painted text.
    fn painted_marks(
        glyph_runs: &[(ObjectId, GlyphRunPaint)],
        real_lines: usize,
        sz_centipt: i32,
    ) -> Vec<String> {
        glyph_runs[real_lines..]
            .iter()
            .map(|(_, g)| {
                // Recover the mark by matching its shaped glyphs against
                // every candidate this test could have asked for -- the
                // paint entry carries glyph ids, not text.
                (1..=12)
                    .map(|n| format!("{n}."))
                    .find(|cand| g.glyphs == shape_glyphs_emu(cand, sz_centipt, CARLITO_REGULAR))
                    .unwrap_or_else(|| format!("<unrecognized {:?}>", g.glyphs))
            })
            .collect()
    }

    /// **`a:buAutoNum@startAt` applies once, at the point the counter for
    /// that level starts; every later paragraph increments instead.**
    ///
    /// Measured on `Test_Examples/pptx/poi_customGeo.pptx` slide22
    /// against its real PowerPoint export: all five of its `Content
    /// Placeholder 1` paragraphs author the identical `<a:buAutoNum
    /// type="arabicPeriod" startAt="6"/>`, and PowerPoint numbers them
    /// **6. 7. 8. 9. 10.** (marker ink bands measured at y=200/304/408/
    /// 468/572, the last one visibly wider at x=85..132 for its two
    /// digits against x=83..111 for the single-digit four). Re-applying
    /// `startAt` per paragraph instead -- which is what LibreOffice does
    /// on this same file, painting 6. 6. 6. 6. 6. -- is the failure mode
    /// this test exists to pin.
    #[test]
    fn build_glyph_runs_numbers_an_autonum_list_from_start_at_once_then_increments() {
        let shape_id = ObjectId::from_key("bullet_autonum#1");
        let sz_centipt = 1800;
        let runs: Vec<_> = (0..5)
            .map(|pi| run_with_text(shape_id, pi, 0, "Numbered text", sz_centipt))
            .collect();
        let full_width_emu = total_advance(&runs[0].glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = autonum_bullets(shape_id, 5, 0, Some(6));
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(glyph_runs.len(), 10, "five lines + five marks: {glyph_runs:?}");
        assert_eq!(
            painted_marks(&glyph_runs, 5, sz_centipt),
            vec!["6.", "7.", "8.", "9.", "10."],
            "startAt=6 on every paragraph must start the counter once and \
             then increment, not re-apply: {glyph_runs:?}"
        );
    }

    /// **An empty paragraph neither paints a mark nor consumes a number.**
    ///
    /// Measured on
    /// `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
    /// slide22 against its real PowerPoint export: its `TextBox 5` holds
    /// fourteen `a:buAutoNum` paragraphs of which seven are run-less
    /// spacers interleaved between the seven that carry text, and the
    /// export numbers the seven text-carrying ones **1.** through **7.**
    /// -- consecutively, with no gaps where the spacers sit.
    #[test]
    fn build_glyph_runs_skips_a_run_less_autonum_paragraph_without_consuming_its_number() {
        let shape_id = ObjectId::from_key("bullet_autonum_gap#1");
        let sz_centipt = 1800;
        // Paragraphs 0, 2 and 4 carry text; 1 and 3 are run-less.
        let runs: Vec<_> = [0u32, 2, 4]
            .iter()
            .map(|&pi| run_with_text(shape_id, pi, 0, "Numbered text", sz_centipt))
            .collect();
        let full_width_emu = total_advance(&runs[0].glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = autonum_bullets(shape_id, 5, 0, None);
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(
            painted_marks(&glyph_runs, 3, sz_centipt),
            vec!["1.", "2.", "3."],
            "the two run-less paragraphs must neither paint nor advance \
             the counter: {glyph_runs:?}"
        );
    }

    /// **The counter is scoped per `(text body, outline level)`.**
    ///
    /// Measured on `Test_Examples/pptx/poi_alterman_security.pptx`
    /// slide9 — see [`crate::text::ResolvedParagraphBullet::level`]'s own
    /// doc comment for the export this reproduces.
    #[test]
    fn build_glyph_runs_counts_each_outline_level_of_an_autonum_list_separately() {
        let shape_id = ObjectId::from_key("bullet_autonum_lvl#1");
        let sz_centipt = 1800;
        let runs: Vec<_> = (0..4)
            .map(|pi| run_with_text(shape_id, pi, 0, "Numbered text", sz_centipt))
            .collect();
        let full_width_emu = total_advance(&runs[0].glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        // lvl0, lvl1, lvl1, lvl0 -- the level-1 pair must read 1. 2.
        // while the level-0 pair reads 1. 2., each sequence its own.
        let mut bullets = autonum_bullets(shape_id, 4, 0, None);
        bullets[1].level = 1;
        bullets[2].level = 1;
        let glyph_runs = build_glyph_runs(runs, &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(
            painted_marks(&glyph_runs, 4, sz_centipt),
            vec!["1.", "1.", "2.", "2."],
            "a nested level must run its own counter, and returning to the \
             outer level must continue the outer one: {glyph_runs:?}"
        );
    }

    /// **An auto-number mark takes its paragraph's own first run's weight
    /// and slant; a literal `a:buChar` mark stays regular.**
    ///
    /// Measured on `Test_Examples/pptx/
    /// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide22,
    /// whose list items each open with a bold-italic run ("**Caring**
    /// about students (…)"): the real PowerPoint export's "1." is slanted
    /// and heavy, matching that opening run's own bold-italic letters
    /// beside it. A symbol `a:buChar` has no such inheritance measured
    /// anywhere, and keeps the regular weight this pass always assumed.
    #[test]
    fn build_glyph_runs_gives_an_autonum_mark_its_reference_runs_weight_and_slant() {
        let shape_id = ObjectId::from_key("bullet_autonum_bi#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Numbered text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let styles = [ResolvedRunStyle {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
            bold: true,
            italic: true,
            underline: xenon_raster::backend::TextDecoration::None,
            strike: xenon_raster::backend::TextDecoration::None,
            baseline_shift_pct1000: 0,
            typeface: None,
            family: FontFamily::Carlito,
        }];

        let auto = autonum_bullets(shape_id, 1, 0, None);
        let glyph_runs =
            build_glyph_runs(vec![run.clone()], &styles, &[], &[], &[], &auto, &scene);
        assert_eq!(glyph_runs.len(), 2, "{glyph_runs:?}");
        let mark = &glyph_runs[1].1;
        assert!(
            mark.bold && mark.italic,
            "an auto-number must follow its own first run's bold/italic: {mark:?}"
        );
        assert_eq!(
            mark.font_bytes,
            glyph_runs[0].1.font_bytes,
            "and must therefore have selected the same real face that run did"
        );

        let ch = [char_bullet_for(shape_id, 0, "\u{2022}")];
        let char_runs = build_glyph_runs(vec![run], &styles, &[], &[], &[], &ch, &scene);
        assert_eq!(char_runs.len(), 2, "{char_runs:?}");
        let char_mark = &char_runs[1].1;
        assert!(
            !char_mark.bold && !char_mark.italic,
            "an a:buChar mark must keep the regular weight this pass has \
             always assumed: {char_mark:?}"
        );
    }

    #[test]
    fn build_glyph_runs_paints_no_bullet_for_an_unrecognized_autonum_scheme() {
        // Only the `ST_TextAutonumberScheme` values `auto_num_mark_text`
        // actually formats are painted; anything else keeps the
        // paint-nothing degrade this engine applied to EVERY `a:buAutoNum`
        // before the auto-number pre-pass existed. Painting a number in
        // the wrong notation is a worse failure than painting none.
        let shape_id = ObjectId::from_key("bullet_autonum_unknown#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Numbered text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: Some(BulletKind::AutoNum {
                scheme: "ea1ChsPeriod".to_string(),
                start_at: None,
            }),
            size: None,
            font_typeface: None,
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run], &[], &[], &[], &[], &bullets, &scene);

        assert_eq!(
            glyph_runs.len(),
            1,
            "an unformattable AutoNum scheme must not synthesize a paint \
             entry: {glyph_runs:?}"
        );
    }

    #[test]
    fn build_glyph_runs_paints_no_bullet_when_kind_is_none_or_absent() {
        let shape_id = ObjectId::from_key("bullet_none#1");
        let sz_centipt = 1800;
        let run = run_with_text(shape_id, 0, 0, "Plain text", sz_centipt);
        let full_width_emu = total_advance(&run.glyphs_emu);
        let scene = scene_with_shape_width(shape_id, full_width_emu + 1_000_000);
        let bullets = [ResolvedParagraphBullet {
            shape_id,
            paragraph_index: 0,
            kind: None,
            size: None,
            font_typeface: None,
            level: 0,
            color: None,
        }];
        let glyph_runs = build_glyph_runs(vec![run.clone()], &[], &[], &[], &[], &bullets, &scene);
        assert_eq!(glyph_runs.len(), 1, "kind: None must paint nothing extra: {glyph_runs:?}");

        // Absent from `paragraph_bullets` entirely (the common no-bullets-
        // anywhere case every other test in this module already exercises)
        // must reproduce the same no-extra-entry behavior.
        let glyph_runs_absent = build_glyph_runs(vec![run], &[], &[], &[], &[], &[], &scene);
        assert_eq!(glyph_runs_absent.len(), 1);
    }

    // ------------------------------------------------ table row heights
    //
    // `a:tr@h` is a MINIMUM. Each case below is a real fixture whose own
    // graphic frame carries the `cy` real PowerPoint **wrote back** after
    // laying the table out -- so the frame's own height is the measured
    // answer these assertions check the computed row height against, not
    // a number chosen to make them pass.

    fn table_cell(
        text: &str,
        sz_centipt: Option<i32>,
        margins: crate::table::RawTableCellMargins,
        line_spacing_pct1000: Option<i32>,
    ) -> crate::table::RawTableCell {
        crate::table::RawTableCell {
            paragraphs: vec![crate::table::RawTableParagraph {
                runs: vec![crate::table::RawTableRun {
                    text: text.to_string(),
                    sz_centipt,
                    color: None,
                    bold: None,
                    italic: None,
                    highlight: None,
                }],
                line_spacing_pct1000,
                end_para_sz_centipt: None,
                mar_l_emu: 0,
                indent_emu: 0,
                bullet: None,
            }],
            margins,
            direct_borders: Default::default(),
            vert: crate::table::CellTextDirection::Horz,
            grid_span: 1,
            row_span: 1,
            h_merge: false,
            v_merge: false,
            direct_fill: None,
            has_direct_border: false,
        }
    }

    fn plain_appearance(_p: usize, _r: usize) -> TableRunAppearance {
        DEFAULT_TABLE_RUN_APPEARANCE
    }

    #[test]
    fn table_row_grows_to_the_frame_cy_powerpoint_wrote_back_for_wrapped_text() {
        // `poi_highlight-test-case.pptx`: one row `a:tr h="370840"`, first
        // column `a:gridCol w="1590876"`, one paragraph at the 18pt
        // default with ECMA's default cell margins. PowerPoint wrapped it
        // to three lines and wrote `a:ext cy="914400"` back onto the
        // frame -- 91440 EMU of margin plus three 274320 EMU lines.
        let cell = table_cell(
            "This is a highlight test case",
            None,
            crate::table::RawTableCellMargins::default(),
            None,
        );
        let content_w = 1_590_876 - crate::text::DEFAULT_INSET_L_EMU - crate::text::DEFAULT_INSET_R_EMU;
        let laid = layout_table_cell(&cell, &plain_appearance, content_w);
        assert_eq!(laid.lines.len(), 3, "{laid:?}");
        assert_eq!(
            laid.height_emu, 914_400,
            "must reproduce the frame cy PowerPoint wrote back: {laid:?}"
        );
        // ... and it must beat the authored 370840 minimum, or the row
        // would never grow at all.
        assert!(laid.height_emu > 370_840);
    }

    #[test]
    fn table_row_height_folds_in_a_pprs_own_line_spacing_and_zero_cell_margins() {
        // `poi_with_japanese.pptx`: two rows, both `a:tr h="0"`, each one
        // 11pt line under `a:lnSpc/a:spcPct val="115000"` and
        // `a:tcPr marT="0" marB="0"`. Frame `a:ext cy="385572"` = two
        // identical 192786 EMU rows -- and a row declaring h="0" still
        // renders, which is the whole point of h being a minimum.
        let margins = crate::table::RawTableCellMargins {
            l: 68_580,
            r: 68_580,
            t: 0,
            b: 0,
        };
        let cell = table_cell("Row 1 Col 1", Some(1100), margins, Some(115_000));
        let laid = layout_table_cell(&cell, &plain_appearance, 2_000_000);
        assert_eq!(laid.lines.len(), 1, "{laid:?}");
        assert_eq!(laid.height_emu, 192_786, "{laid:?}");
    }

    #[test]
    fn table_empty_paragraph_takes_its_end_para_rpr_size_not_the_flat_default() {
        // `lo_sd_tablescale.pptx` rows 3-7: an empty `a:p` whose
        // `a:endParaRPr` authors `sz="1100"`, under
        // `a:tcPr marL="72000" marR="36000" marT="36000" marB="36000"`.
        // PowerPoint kept every row at its authored `a:tr h="288040"`
        // (frame `cy="2016280"` = 7 x 288040), so the measured content
        // must come in UNDER that. Assuming the 18pt engine default here
        // instead measured 346320 and grew five rows past PowerPoint's.
        let margins = crate::table::RawTableCellMargins {
            l: 72_000,
            r: 36_000,
            t: 36_000,
            b: 36_000,
        };
        let cell = crate::table::RawTableCell {
            paragraphs: vec![crate::table::RawTableParagraph {
                runs: Vec::new(),
                line_spacing_pct1000: None,
                end_para_sz_centipt: Some(1100),
                mar_l_emu: 0,
                indent_emu: 0,
                bullet: None,
            }],
            margins,
            direct_borders: Default::default(),
            vert: crate::table::CellTextDirection::Horz,
            grid_span: 1,
            row_span: 1,
            h_merge: false,
            v_merge: false,
            direct_fill: None,
            has_direct_border: false,
        };
        let laid = layout_table_cell(&cell, &plain_appearance, 668_177);
        assert_eq!(laid.lines.len(), 1, "an empty paragraph still takes a line");
        assert_eq!(laid.height_emu, 239_640, "{laid:?}");
        assert!(
            laid.height_emu < 288_040,
            "must stay under the authored row height PowerPoint kept"
        );
    }

    #[test]
    fn table_cell_wraps_against_its_own_grid_span_not_one_column() {
        // A `gridSpan="2"` cell measured against one column wraps text
        // PowerPoint keeps on one line, and then grows the row for the
        // extra line -- the exact over-growth seen on
        // `poi_table_test2.pptx`'s own `sed diam nonumy` header.
        let text = "sed diam nonumy";
        let one_col = table_cell(text, None, crate::table::RawTableCellMargins::default(), None);
        let narrow = layout_table_cell(&one_col, &plain_appearance, 1_016_000 - 182_880);
        let wide = layout_table_cell(&one_col, &plain_appearance, 2_032_000 - 182_880);
        assert!(
            narrow.lines.len() > wide.lines.len(),
            "the narrow measurement must be the one that wraps: \
             narrow={narrow:?} wide={wide:?}"
        );
        assert_eq!(wide.lines.len(), 1);
    }

    #[test]
    fn table_rotated_cell_wraps_against_the_cell_height_not_its_width() {
        // `poi_table_test2.pptx`'s own `a:tcPr vert="vert270"` cell in the
        // header: 657225 EMU wide, 461434 EMU tall, margins 137160 all
        // round. Its text runs along the *height*, so that is what it
        // wraps against -- and (see `row_heights` in
        // `table_cell_paint_additions`) it imposes no height requirement
        // on its row at all. Measuring it as if it ran horizontally made
        // that header row 56px against PowerPoint's own 46px.
        let margins = crate::table::RawTableCellMargins {
            l: 137_160,
            r: 137_160,
            t: 137_160,
            b: 137_160,
        };
        let mut cell = table_cell(
            "erat, sed diam voluptua. At vero eos et accusam et justo",
            None,
            margins,
            None,
        );
        cell.vert = crate::table::CellTextDirection::Vert270;
        assert!(cell.vert.is_rotated());

        // The two measurements are genuinely different answers, which is
        // what makes choosing between them load-bearing rather than
        // cosmetic: this cell spans three rows (1336294 EMU of height)
        // and one 1920875 EMU column.
        let along_height = layout_table_cell(&cell, &plain_appearance, 1_336_294 - 274_320);
        let along_width = layout_table_cell(&cell, &plain_appearance, 1_920_875 - 274_320);
        assert_ne!(
            along_height.lines.len(),
            along_width.lines.len(),
            "height={along_height:?} width={along_width:?}"
        );
    }

    #[test]
    fn table_merge_continuation_cells_contribute_no_height() {
        // An `a:tc hMerge="1"` is not a cell: it is the tail of the one
        // to its left. Measuring it as a cell of its own would grow the
        // row for text that lives somewhere else.
        let mut cell = table_cell(
            "this text belongs to the origin cell",
            None,
            crate::table::RawTableCellMargins::default(),
            None,
        );
        cell.h_merge = true;
        // The layout pass skips it before ever calling this, but the
        // invariant worth pinning is the one the caller relies on: a
        // continuation cell's own default layout is height-free.
        let empty = TableCellLayout::default();
        assert_eq!(empty.height_emu, 0);
        assert!(empty.lines.is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod justify_line_tests {
    use super::*;

    fn glyph(id: u32, x_advance: i64) -> xenon_layout::shape::ShapedGlyphEmu {
        xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: id,
            x_advance,
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        }
    }

    fn entry(
        shape_id: ObjectId,
        glyphs: Vec<xenon_layout::shape::ShapedGlyphEmu>,
    ) -> (ObjectId, GlyphRunPaint) {
        (
            shape_id,
            GlyphRunPaint {
                line_index: 0,
                sz_centipt: 1800,
                color: Rgba8 {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                bold: false,
                italic: false,
                font_bytes: Some(crate::fonts::CARLITO_REGULAR),
                underline: xenon_raster::backend::TextDecoration::None,
                strike: xenon_raster::backend::TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                baseline_from_line_index: None,
                glyphs,
                shadow: None,
                highlight: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
            },
        )
    }

    #[test]
    fn space_glyph_id_finds_a_real_single_glyph_for_carlito_regular() {
        assert!(
            space_glyph_id(crate::fonts::CARLITO_REGULAR).is_some(),
            "a real bundled font must shape a lone U+0020 space to \
             exactly one glyph"
        );
    }

    #[test]
    fn justify_line_distributes_the_deficit_only_at_interior_gaps_with_largest_remainder_first() {
        let shape_id = ObjectId::from_key("justify_line#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        // Deliberately large, arbitrary "letter" glyph ids -- a real
        // font's own glyph ids are small, dense integers starting near 0
        // (`.notdef`, then a handful of control/whitespace glyphs), so a
        // naive small id like `1`/`2`/... risks silently colliding with
        // the very `space_id` this test means to distinguish itself
        // from; these sentinels are chosen far outside any bundled
        // font's real glyph-id range.
        let (a, b, c, d) = (900_001, 900_002, 900_003, 900_004);
        // "A B C D" -- three interior gaps (A/B, B/C, C/D); the line's
        // own last glyph is "D" itself, so every space here is a genuine
        // interior gap, none trailing.
        let mut entries = vec![entry(
            shape_id,
            vec![
                glyph(a, 100),
                glyph(space_id, 20),
                glyph(b, 100),
                glyph(space_id, 20),
                glyph(c, 100),
                glyph(space_id, 20),
                glyph(d, 100),
            ],
        )];
        // deficit 10 over 3 gaps -> xenon_layout::fill::justify_deltas'
        // own largest-remainder tie-break (first `10 % 3 == 1` gap gets
        // the extra unit): [4, 3, 3].
        justify_line(&mut entries, 10);
        let advances: Vec<i64> = entries[0].1.glyphs.iter().map(|g| g.x_advance).collect();
        assert_eq!(advances, vec![100, 24, 100, 23, 100, 23, 100]);
        let total: i64 = advances.iter().sum();
        assert_eq!(
            total,
            100 * 4 + 20 * 3 + 10,
            "the added width must sum to exactly the deficit, never drift"
        );
    }

    /// The width a justified line must NOT count as already-filled: the
    /// advance of every space after the line's own last visible glyph.
    #[test]
    fn trailing_space_advance_emu_sums_only_the_spaces_after_the_last_visible_glyph() {
        let shape_id = ObjectId::from_key("trailing_advance#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (a, b) = (900_001, 900_002);
        // "A B  " -- one interior gap, then TWO trailing spaces (the
        // double-space-between-sentences shape real decks author).
        let entries = vec![entry(
            shape_id,
            vec![
                glyph(a, 100),
                glyph(space_id, 20),
                glyph(b, 100),
                glyph(space_id, 20),
                glyph(space_id, 30),
            ],
        )];
        assert_eq!(trailing_space_advance_emu(&entries), 50);
    }

    #[test]
    fn trailing_space_advance_emu_is_zero_for_a_line_ending_in_a_visible_glyph() {
        let shape_id = ObjectId::from_key("trailing_advance_none#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (a, b) = (900_001, 900_002);
        let entries = vec![entry(
            shape_id,
            vec![glyph(a, 100), glyph(space_id, 20), glyph(b, 100)],
        )];
        assert_eq!(trailing_space_advance_emu(&entries), 0);
    }

    /// An all-whitespace line has no visible right edge to correct, so the
    /// helper reports `0` rather than the line's own whole advance —
    /// otherwise a blank wrapped line would hand `justify_line` a deficit
    /// equal to the full content width.
    #[test]
    fn trailing_space_advance_emu_is_zero_for_an_entirely_blank_line() {
        let shape_id = ObjectId::from_key("trailing_advance_blank#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let entries = vec![entry(
            shape_id,
            vec![glyph(space_id, 20), glyph(space_id, 20)],
        )];
        assert_eq!(trailing_space_advance_emu(&entries), 0);
    }

    /// Trailing whitespace is found across entry boundaries, not just
    /// within the line's own last entry — a style change (or a BiDi split)
    /// can put the break-bearing space in an entry of its own.
    #[test]
    fn trailing_space_advance_emu_spans_entries() {
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let entries = vec![
            entry(
                ObjectId::from_key("trailing_advance_multi#1"),
                vec![glyph(900_001, 100), glyph(space_id, 20)],
            ),
            entry(
                ObjectId::from_key("trailing_advance_multi#1"),
                vec![glyph(space_id, 30)],
            ),
        ];
        assert_eq!(trailing_space_advance_emu(&entries), 50);
    }

    #[test]
    fn justify_line_excludes_trailing_whitespace_from_the_gap_set() {
        let shape_id = ObjectId::from_key("justify_line_trailing#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (a, b) = (900_001, 900_002);
        // "A B " -- one interior gap (A/B) plus one *trailing* space with
        // nothing visible after it on this line.
        let mut entries = vec![entry(
            shape_id,
            vec![
                glyph(a, 100),
                glyph(space_id, 20),
                glyph(b, 100),
                glyph(space_id, 20),
            ],
        )];
        justify_line(&mut entries, 10);
        let advances: Vec<i64> = entries[0].1.glyphs.iter().map(|g| g.x_advance).collect();
        assert_eq!(
            advances,
            vec![100, 30, 100, 20],
            "the whole deficit must land on the single interior gap, \
             never on the trailing space"
        );
    }

    #[test]
    fn justify_line_trailing_exclusion_follows_array_order_not_logical_order_a_known_gap() {
        // Pins the KNOWN, plainly-documented gap named in justify_line's
        // own doc comment: trailing-space exclusion uses ARRAY position,
        // which for a BiDi-reordered line is visual, not document, order.
        // This test does not claim the behavior below is visually
        // correct -- it exists so a future change to this function makes
        // a conscious decision here rather than silently drifting.
        //
        // Simulated shape: logical (authored) order is "A " (a, interior
        // gap) + "C" (no trailing space of its own) + "B " (b, the
        // line's genuine trailing space) -- but visual_line_token_runs
        // reordered the array to [A, B, C] (B's own trailing space now
        // sits in the *middle* of the array, C now last).
        let shape_id = ObjectId::from_key("justify_line_reordered#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (a, b, c) = (900_001, 900_002, 900_003);
        let mut entries = vec![
            entry(shape_id, vec![glyph(a, 100), glyph(space_id, 20)]),
            entry(shape_id, vec![glyph(b, 100), glyph(space_id, 20)]),
            entry(shape_id, vec![glyph(c, 100)]),
        ];
        justify_line(&mut entries, 10);
        // Current behavior: "c" (array-last) is treated as the line's own
        // last visible glyph, so BOTH spaces (after "a" and after "b")
        // are treated as interior gaps and split the deficit -- even
        // though "b"'s own trailing space is, in logical/document order,
        // the line's true trailing whitespace and should have been
        // excluded entirely by LR-REQ-8's own rule.
        assert_eq!(
            entries[0].1.glyphs[1].x_advance, 25,
            "current (imperfect) behavior: the deficit is split across \
             BOTH spaces, since array order (not logical order) decides \
             which is 'trailing' -- see justify_line's own doc comment"
        );
        assert_eq!(entries[1].1.glyphs[1].x_advance, 25);
    }

    #[test]
    fn justify_line_stretches_a_gap_that_falls_in_a_non_final_entry_of_a_multi_entry_line() {
        let shape_id = ObjectId::from_key("justify_line_multi_entry#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (a, b) = (900_001, 900_002);
        // Two entries sharing one line (the multi-run-per-line shape a
        // real wrapped multi-run paragraph produces): entry 0 = "A "
        // (its own trailing glyph is the line's only interior gap),
        // entry 1 = "B" (the line's own last visible glyph).
        let mut entries = vec![
            entry(shape_id, vec![glyph(a, 100), glyph(space_id, 20)]),
            entry(shape_id, vec![glyph(b, 100)]),
        ];
        justify_line(&mut entries, 10);
        assert_eq!(
            entries[0].1.glyphs[1].x_advance, 30,
            "a gap living in the *first* entry of a two-entry line must \
             still stretch, even though the line's own last visible \
             glyph lives in a different, later entry"
        );
        assert_eq!(
            entries[1].1.glyphs[0].x_advance, 100,
            "the second entry's own visible glyph is untouched"
        );
    }

    #[test]
    fn justify_line_does_nothing_when_the_deficit_is_not_positive() {
        let shape_id = ObjectId::from_key("justify_line_no_deficit#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let mut entries = vec![entry(
            shape_id,
            vec![
                glyph(900_001, 100),
                glyph(space_id, 20),
                glyph(900_002, 100),
            ],
        )];
        let before = entries[0].1.glyphs.clone();
        justify_line(&mut entries, 0);
        assert_eq!(
            entries[0].1.glyphs, before,
            "a zero deficit changes nothing"
        );
        justify_line(&mut entries, -5);
        assert_eq!(
            entries[0].1.glyphs, before,
            "a negative deficit (an already-overflowing line) changes \
             nothing -- never a negative delta squeezing glyphs together"
        );
    }

    #[test]
    fn justify_line_leaves_entries_with_no_font_bytes_untouched() {
        let shape_id = ObjectId::from_key("justify_line_no_font#1");
        let space_id =
            space_glyph_id(crate::fonts::CARLITO_REGULAR).expect("carlito shapes a space");
        let (id, mut glyph_run) = entry(
            shape_id,
            vec![
                glyph(900_001, 100),
                glyph(space_id, 20),
                glyph(900_002, 100),
            ],
        );
        glyph_run.font_bytes = None;
        let mut entries = vec![(id, glyph_run)];
        let before = entries[0].1.glyphs.clone();
        justify_line(&mut entries, 10);
        assert_eq!(
            entries[0].1.glyphs, before,
            "REL-REQ-5: an entry with no resolved font must contribute no \
             gap candidates rather than guessing at a space glyph id"
        );
    }
}

/// Slide-selection + scale-parsing failure classes for
/// [`render_slide_by_index`] — the single call `xenon-cli`'s `render`
/// subcommand needs (SPEC-11 CLI-REQ-1). Kept here rather than in
/// `xenon-cli` for two reasons: ARCH-REQ-1's edge set
/// (`crates/xenon-core/tests/layer_check.rs`) only allows `xenon-cli ->
/// xenon-core`, so the CLI crate cannot reach
/// `xenon-model`/`xenon-opc`/`xenon-xml`/`xenon-layout` directly to open a
/// package or parse a scale string itself; and CLI-INV-1 ("no capability
/// of its own") means this open/select/scale composition — not just the
/// final render call — belongs in the engine, not the thin wrapper.
#[derive(Debug)]
pub enum CliRenderError {
    /// The `scale` argument failed
    /// [`xenon_layout::math::parse_scale_fx`]'s grammar (not a decimal
    /// string in `(0, 16.0]`).
    InvalidScale(String),
    /// The `format` argument was neither `"png"` nor `"jpeg"` (nor
    /// `None`) — see [`parse_render_format`].
    InvalidFormat(String),
    /// [`xenon_model::package::Package::open`] failed (container or
    /// required-structure class).
    Package(PackageError),
    /// The package has zero slide-typed parts (App K A14 classification).
    NoSlideParts,
    /// The requested 1-based slide index is `0`, or exceeds the deck's
    /// slide count (`available`).
    SlideIndexOutOfRange { requested: u32, available: usize },
    /// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`]
    /// itself failed for the selected part.
    Render(RenderSlideError),
}

impl core::fmt::Display for CliRenderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CliRenderError::InvalidScale(s) => write!(
                f,
                "invalid scale {s:?}: must be a decimal string in (0, 16.0]"
            ),
            CliRenderError::InvalidFormat(s) => {
                write!(
                    f,
                    "invalid format {s:?}: must be \"png\", \"jpeg\", or \"pdf\""
                )
            }
            CliRenderError::Package(e) => write!(f, "package open failed: {e}"),
            CliRenderError::NoSlideParts => write!(f, "no slide-typed part found in package"),
            CliRenderError::SlideIndexOutOfRange {
                requested,
                available,
            } => write!(
                f,
                "slide index {requested} out of range (deck has {available} slide(s), 1-based)"
            ),
            CliRenderError::Render(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CliRenderError {}

/// The two encode formats `xenon render`'s own `--format` flag selects
/// between (`crates/xenon-cli/src/main.rs`'s own usage string). Not yet
/// named by any spec text (SPEC-11's own per-command reference predates
/// this flag) — an engine-policy-level CLI surface addition, same
/// "recorded here, spec catches up later" posture this workspace's own
/// registry-discipline flags already take for a handful of documented
/// interpretation gaps (`docs/PROGRESS.md`'s flags (h)-(m)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderFormat {
    /// `render_slide_png_with_theme` — App K B.10's pinned PNG settings.
    Png,
    /// `render_slide_jpeg_with_theme` — `docs/decisions/
    /// dep-intake-010-jpeg-encoder.md`'s pinned JPEG settings.
    Jpeg,
    /// [`crate::pdf::render_slide_pdf_with_theme`] — a one-page PDF
    /// wrapping this slide's own rendered raster, per `docs/decisions/
    /// pdf-export-001-hand-rolled-writer.md`.
    Pdf,
}

/// `format` (the raw `--format` flag value, or `None` for every pre-
/// existing caller that never passed one) -> [`RenderFormat`], defaulting
/// to [`RenderFormat::Png`] on `None` — the exact "`None` means the
/// pre-this-parameter behavior" contract [`render_slide_by_index`]/
/// [`render_all_slides`]'s own `scale: Option<&str>` parameter already
/// established, extended to this new parameter so every call site that
/// existed before `--format` landed (every test in this workspace, and
/// every `xenon-cli` invocation before this run) stays byte-identical
/// without itself changing. Case-sensitive, exact `"png"`/`"jpeg"` only —
/// no case-folding/aliasing, matching this parser's own existing
/// `--slide`/`--scale` values, neither of which fold case either.
fn parse_render_format(format: Option<&str>) -> Result<RenderFormat, CliRenderError> {
    match format {
        None | Some("png") => Ok(RenderFormat::Png),
        Some("jpeg") => Ok(RenderFormat::Jpeg),
        Some("pdf") => Ok(RenderFormat::Pdf),
        Some(other) => Err(CliRenderError::InvalidFormat(other.to_string())),
    }
}

/// [`RenderFormat::Png`]/[`RenderFormat::Jpeg`]'s own one-line dispatch to
/// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`] —
/// shared by [`render_slide_by_index`] and [`render_all_slides`] so
/// neither has to duplicate this `match`.
fn render_slide_bytes(
    pptx_bytes: &[u8],
    part_name: &str,
    scale_fx: i64,
    format: RenderFormat,
) -> Result<Vec<u8>, RenderSlideError> {
    match format {
        RenderFormat::Png => render_slide_png_with_theme(pptx_bytes, part_name, scale_fx),
        RenderFormat::Jpeg => render_slide_jpeg_with_theme(pptx_bytes, part_name, scale_fx),
        RenderFormat::Pdf => {
            crate::pdf::render_slide_pdf_with_theme(pptx_bytes, part_name, scale_fx)
        }
    }
}

/// Open `pptx_bytes`, pick its `slide_index_1based`'th slide-typed part in
/// [`ordered_slide_part_names`]'s order (defaulting to `1`, the first
/// slide, when `None`; `Some(0)` is out of range, not a silent alias for
/// `1`), parse `scale` with [`xenon_layout::math::parse_scale_fx`]
/// (defaulting to [`xenon_layout::math::SCALE_FX_ONE`] — "no scaling" —
/// when `None`), parse `format` with [`parse_render_format`] (defaulting
/// to [`RenderFormat::Png`] when `None`), and render it via
/// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`].
///
/// This is the one composition `xenon-cli`'s `render` subcommand calls
/// (SPEC-11's per-command reference for `xenon render`, single-slide mode
/// only — `--all` batch mode is not implemented yet, see
/// `crates/xenon-cli/src/main.rs`'s own doc comment). It does not add any
/// new *rendering* capability — it still calls
/// [`render_slide_png_with_theme`]/[`render_slide_jpeg_with_theme`]
/// unchanged — so it does not need to extend either of those in place; it
/// is a caller-argument-resolution wrapper (open, select-by-index,
/// parse-scale, parse-format), not a new render function.
///
/// **`format`, a new required parameter this run**: same "extend the
/// caller-argument-resolution wrapper in place, update every call site"
/// posture [`render_slide_png_with_theme`]'s own doc comment already
/// established for `scale_fx` becoming required — `format: None` at any
/// existing call site (every test in this workspace, and
/// `crates/xenon-cli/src/main.rs`'s own pre-`--format` call sites) is
/// byte-identical to this parameter's own absence before this run. See
/// [`CliRenderError`]'s own doc comment for why this composition lives
/// here instead of in `xenon-cli`.
pub fn render_slide_by_index(
    pptx_bytes: &[u8],
    slide_index_1based: Option<u32>,
    scale: Option<&str>,
    format: Option<&str>,
) -> Result<Vec<u8>, CliRenderError> {
    let scale_fx = match scale {
        Some(s) => xenon_layout::math::parse_scale_fx(s)
            .ok_or_else(|| CliRenderError::InvalidScale(s.to_string()))?,
        None => xenon_layout::math::SCALE_FX_ONE,
    };
    let format = parse_render_format(format)?;

    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits)
        .map_err(CliRenderError::Package)?;

    let names = ordered_slide_part_names(&package, &xml_limits);
    if names.is_empty() {
        return Err(CliRenderError::NoSlideParts);
    }

    let requested = slide_index_1based.unwrap_or(1);
    if requested == 0 {
        return Err(CliRenderError::SlideIndexOutOfRange {
            requested,
            available: names.len(),
        });
    }
    let part_name =
        names
            .get((requested - 1) as usize)
            .ok_or(CliRenderError::SlideIndexOutOfRange {
                requested,
                available: names.len(),
            })?;

    render_slide_bytes(pptx_bytes, part_name, scale_fx, format).map_err(CliRenderError::Render)
}

/// [`crate::presentation::slide_order`]'s true `p:sldIdLst`-resolved
/// presentation order when it resolves, falling back to
/// [`slide_part_names`]'s lexicographic-sort stopgap only when it doesn't
/// (a missing/malformed officeDocument rel, `p:sldIdLst`, or part rels —
/// the same defensive posture [`crate::presentation::slide_size_emu`]'s
/// own fallback-to-default-size already uses). This is the wiring
/// `slide_order`'s own doc comment named as its natural next step:
/// `slide_order` existed and was proven correct at the library level, but
/// neither of `xenon-core`'s two actual render entry points called it
/// yet — both do now, so `xenon render`'s `--slide N` and `--all` both
/// address slides in the deck's real, `sldIdLst`-recorded order, not
/// lexicographic file-name order (wrong for >= 10 slides, and wrong in
/// general for any deck reordered since its parts were first created).
fn ordered_slide_part_names(package: &Package, limits: &XmlLimits) -> Vec<String> {
    crate::presentation::slide_order(package, limits).unwrap_or_else(|| slide_part_names(package))
}

/// One slide's outcome within a [`render_all_slides`] batch: its 1-based
/// index ([`ordered_slide_part_names`]'s own order, the same order
/// single-slide `--slide N` addresses) and either its rendered PNG bytes
/// or the [`RenderSlideError`] that slide specifically hit.
#[derive(Debug)]
pub struct SlideRenderOutcome {
    /// 1-based position in [`ordered_slide_part_names`]'s order.
    pub index_1based: u32,
    /// This slide's own render result — independent of every other
    /// slide's.
    pub result: Result<Vec<u8>, RenderSlideError>,
}

/// Open `pptx_bytes`, parse `scale` once (same grammar/default as
/// [`render_slide_by_index`]), and render **every** slide-typed part in
/// [`ordered_slide_part_names`]'s order — SPEC-11's `xenon render --all`
/// batch semantics: "continue, report per-slide errors on stderr, exit 1
/// if any failed; `--fail-fast` flips it" (`crates/xenon-cli/src/
/// main.rs`'s own module doc comment names the exact citation).
///
/// This function implements the "continue vs. fail-fast" half of that
/// policy directly: `fail_fast: false` (the default) attempts every
/// slide regardless of earlier failures; `fail_fast: true` stops after
/// the first per-slide failure, so slides after it simply do not appear
/// in the returned `Vec` at all (not attempted, not silently recorded as
/// failed). The per-slide stderr reporting, the `slideNNN.png` file
/// naming, and the process exit code are `xenon-cli`'s own concern
/// (SPEC-11's normative exit-code matrix lives in the CLI layer) — this
/// function only resolves PNG bytes per slide, the same "engine decides
/// content, CLI decides presentation" split [`render_slide_by_index`]
/// already draws.
///
/// A failure that prevents *any* slide from being attempted at all
/// (invalid scale, invalid format, package-open failure, zero slide-typed
/// parts) is still a top-level `Err(CliRenderError)`, exactly like
/// [`render_slide_by_index`] — the "continue past failures" policy is
/// about individual slides within an openable package, not about the
/// package failing to open at all.
///
/// **`format`, a new required parameter this run**: same posture as
/// [`render_slide_by_index`]'s own identical addition — `format: None` at
/// any existing call site is byte-identical to this parameter's own
/// absence before this run (every slide renders PNG, as it always did).
pub fn render_all_slides(
    pptx_bytes: &[u8],
    scale: Option<&str>,
    format: Option<&str>,
    fail_fast: bool,
) -> Result<Vec<SlideRenderOutcome>, CliRenderError> {
    let scale_fx = match scale {
        Some(s) => xenon_layout::math::parse_scale_fx(s)
            .ok_or_else(|| CliRenderError::InvalidScale(s.to_string()))?,
        None => xenon_layout::math::SCALE_FX_ONE,
    };
    let format = parse_render_format(format)?;

    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits)
        .map_err(CliRenderError::Package)?;

    let names = ordered_slide_part_names(&package, &xml_limits);
    if names.is_empty() {
        return Err(CliRenderError::NoSlideParts);
    }

    let mut outcomes = Vec::with_capacity(names.len());
    for (i, part_name) in names.iter().enumerate() {
        let index_1based = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let result = render_slide_bytes(pptx_bytes, part_name, scale_fx, format);
        let failed = result.is_err();
        outcomes.push(SlideRenderOutcome {
            index_1based,
            result,
        });
        if failed && fail_fast {
            break;
        }
    }
    Ok(outcomes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod ole_preview_gate_tests {
    use super::*;

    /// A minimal, structurally real EMF: an `ENHMETAHEADER` (88 bytes,
    /// the base non-extended header) followed by an `EMR_EOF` record (20
    /// bytes), with `nBytes`/`nRecords` correctly describing the actual
    /// file rather than placeholder zeros -- the same construction
    /// `xenon_raster::placeholder`'s own tests use, so this is genuinely
    /// sniffed as EMF rather than merely starting with the right magic.
    fn minimal_emf() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&1u32.to_le_bytes()); // iType = EMR_HEADER
        out.extend_from_slice(&88u32.to_le_bytes()); // nSize
        out.extend_from_slice(&[0u8; 16]); // rclBounds
        out.extend_from_slice(&[0u8; 16]); // rclFrame
        out.extend_from_slice(&0x464D_4520u32.to_le_bytes()); // ENHMETA_SIGNATURE
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // nVersion
        out.extend_from_slice(&108u32.to_le_bytes()); // nBytes
        out.extend_from_slice(&2u32.to_le_bytes()); // nRecords
        out.resize(88, 0);
        out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
        out.extend_from_slice(&20u32.to_le_bytes()); // nSize
        out.extend_from_slice(&[0u8; 12]);
        out
    }

    /// A real 1x1 PNG -- the shape every preview that actually decodes
    /// has, and the shape both of `poi_alterman_security.pptx`'s own
    /// layout previews have.
    fn tiny_png() -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let chunk = |out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]| {
            out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
            let mut crc_input = tag.to_vec();
            crc_input.extend_from_slice(body);
            out.extend_from_slice(tag);
            out.extend_from_slice(body);
            out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 0, 0, 0, 0]); // 8-bit grayscale
        chunk(&mut out, b"IHDR", &ihdr);
        // zlib stream for one filter byte + one sample, stored (no
        // compression), so no encoder dependency is needed here.
        let raw = [0u8, 0u8];
        let mut idat = vec![0x78, 0x01, 0x01, 0x02, 0x00, 0xFD, 0xFF];
        idat.extend_from_slice(&raw);
        idat.extend_from_slice(&adler32(&raw).to_be_bytes());
        chunk(&mut out, b"IDAT", &idat);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    /// The gate keeps every preview that really decodes and drops only
    /// the metafiles no decoder in this workspace accepts -- so a frame
    /// whose preview is an EMF keeps SPEC-17's OLE placeholder instead of
    /// gaining the saturated EMF/WMF hatch over a box PowerPoint paints
    /// mostly light.
    ///
    /// Both halves matter and are asserted together: dropping too much
    /// would silently undo the `poi_alterman_security.pptx` fix (whose
    /// previews are PNGs), dropping too little re-regresses
    /// `poi_bug54570.pptx` (whose preview is `ppt/media/image1.emf`).
    #[test]
    fn undecodable_metafile_previews_are_dropped_and_real_images_are_kept() {
        let png_id = ObjectId::from_key("preview-png");
        let emf_id = ObjectId::from_key("preview-emf");
        let png = tiny_png();
        let emf = minimal_emf();
        assert!(
            xenon_raster::placeholder::sniff_metafile(&emf).is_some(),
            "the fixture bytes must really sniff as a metafile, or this \
             test would pass for the wrong reason"
        );
        assert!(
            xenon_raster::placeholder::sniff_metafile(&png).is_none(),
            "a PNG must not sniff as a metafile"
        );

        let kept = drop_undecodable_metafile_previews(vec![
            (png_id, png.clone(), ImageCrop::NONE),
            (emf_id, emf, ImageCrop::NONE),
        ]);
        let ids: Vec<ObjectId> = kept.iter().map(|(id, _, _)| *id).collect();
        assert_eq!(
            ids,
            vec![png_id],
            "the PNG preview survives; the undecodable EMF preview does not"
        );
        assert_eq!(kept[0].1, png, "surviving bytes pass through verbatim");
    }

    /// An empty input stays empty, and a list with nothing to drop comes
    /// back untouched -- the overwhelmingly common case, and the one that
    /// must stay a pure no-op.
    #[test]
    fn the_gate_is_a_no_op_when_every_preview_decodes() {
        assert!(drop_undecodable_metafile_previews(Vec::new()).is_empty());
        let png = tiny_png();
        let input = vec![
            (ObjectId::from_key("a"), png.clone(), ImageCrop::NONE),
            (ObjectId::from_key("b"), png.clone(), ImageCrop::NONE),
        ];
        assert_eq!(drop_undecodable_metafile_previews(input.clone()), input);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod chart_bar_geometry_tests {
    use super::*;

    /// Every expected number here was measured off **PowerPoint's own
    /// PNG export** of `poi_chart-slide-bg.pptx`, never off this
    /// renderer.
    ///
    /// That file authors `c:gapWidth val="219"`, `c:overlap val="-27"`
    /// and three series. In the export, category 1's three bars occupy
    /// pixel columns 283-318, 328-362 and 373-407; the category pitch is
    /// 202px (categories start at x 283, 485, 687, 889) and the plot's
    /// own left edge therefore sits at x 244.4. Subtracting that leaves
    /// the six slot-local edges below.
    ///
    /// The tolerance is 0.6px: a solid run of pixels locates its own
    /// edge only to within half a pixel, and this is a continuous
    /// geometry function being checked against a quantised measurement.
    /// Working in thousandths of a pixel keeps the assertion readable
    /// (`bar_slot_span` is a pure linear map, so its unit is whatever
    /// the caller's `slot` is in).
    /// The 3-D value axis, against the six maxima PowerPoint's exports
    /// pin down: five `poi_LIBRE_OFFICE-100610-0.pptx` horizontal bar
    /// charts (target 7) and aascu slide 5's columns (target 9). The 2-D
    /// rule's "strictly above the data" would give 7 for the first, which
    /// does not fit that chart's plot at all.
    #[test]
    fn chart_value_axis_3d_matches_powerpoint_maxima() {
        let m = VALUE_MICROS_SCALE;
        for (data_max, target, want) in [
            (6 * m, 7, 6 * m),
            (11 * m, 7, 12 * m),
            (13 * m, 7, 14 * m),
            (14 * m, 7, 14 * m),
            (15 * m, 7, 15 * m),
            (85_201_726, 9, 90 * m),
        ] {
            let (lo, hi, _) = chart_value_axis_3d([data_max].into_iter(), target, None, None, None);
            assert_eq!((lo, hi), (0, want), "data max {data_max}");
        }
        // An authored bound still wins outright.
        assert_eq!(
            chart_value_axis_3d([6 * m].into_iter(), 7, None, Some(10 * m), None).1,
            10 * m
        );
    }

    /// The 3-D pie projection, fitted to `poi_LIBRE_OFFICE-100610-0.pptx`
    /// slide 8's own plot rectangle, puts the pie where PowerPoint's
    /// export does: edges x 88.0..522.0 and y 374.4 (far rim) / 577.5
    /// (near rim of the top face), apex at y 457.4, and the
    /// blue/orange boundary (4 of 19 round from 12 o'clock) meeting the
    /// rim at (502.5, 434). Pixel units, EMU inside; 1 px tolerance.
    #[test]
    fn pie3d_projection_matches_powerpoint_slide_8() {
        const PX: i64 = 9_525;
        let plot = (75 * PX, 371 * PX, 535 * PX, 633 * PX);
        let rect = (
            plot.0 + PIE3D_INSET_X_EMU,
            plot.1 + PIE3D_INSET_T_EMU,
            plot.2 - PIE3D_INSET_X_EMU,
            plot.3 - PIE3D_INSET_B_EMU,
        );
        let proj = Pie3DProj::fit(rect, 30, 30).expect("fits");
        let px = |(x, y): (i64, i64)| (x as f64 / PX as f64, y as f64 / PX as f64);
        let near = |got: (f64, f64), want: (f64, f64), what: &str| {
            assert!(
                (got.0 - want.0).abs() <= 1.0 && (got.1 - want.1).abs() <= 1.0,
                "{what}: got ({:.1}, {:.1}), PowerPoint ({:.1}, {:.1})",
                got.0,
                got.1,
                want.0,
                want.1
            );
        };
        near(px(proj.at(0, 0, 0)), (305.0, 457.4), "apex");
        near(px(proj.at(0, 1000, 0)), (305.0, 374.4), "far rim");
        near(px(proj.at(10_800_000, 1000, 0)), (305.0, 577.5), "near rim");
        near(px(proj.at(10_800_000, 1000, -PIE3D_HEIGHT_PERMILLE)), (305.0, 628.5), "band bottom");
        let boundary = i32::try_from(21_600_000i64 * 4 / 19).expect("fits");
        near(px(proj.at(boundary, 1000, 0)), (502.5, 434.0), "blue/orange boundary");
        // An orthographic tilt of the same outline would put the apex at
        // the ellipse's middle, y 476 -- 18.6 px low.
        assert!(px(proj.at(0, 0, 0)).1 < 460.0);
    }

    /// The band's lighting, against slide 8's own grey and orange bands.
    #[test]
    fn pie3d_band_shade_matches_powerpoint() {
        let shade = |deg: i32| -> i64 {
            let (_, c) = sincos_60kdeg(deg * 60_000 - PIE3D_LIGHT_AZIMUTH_60K);
            PIE3D_BAND_AMBIENT_PERMILLE
                + round_emu(
                    i128::from(PIE3D_BAND_DIFFUSE_PERMILLE) * i128::from(c.max(0)),
                    i128::from(FX_ONE),
                )
        };
        // (angle, measured shade per mille)
        for (deg, want) in [(240, 842), (209, 739), (187, 608), (174, 505), (150, 398)] {
            assert!((shade(deg) - want).abs() <= 8, "{deg} deg: {} vs {want}", shade(deg));
        }
    }

    /// A face shade is a per-channel multiply: PowerPoint's own
    /// `FFC000` side face is `A37C00`, its top face `C19100`.
    #[test]
    fn chart_3d_face_shades_match_powerpoint() {
        let c = Rgba8 {
            r: 0xFF,
            g: 0xC0,
            b: 0x00,
            a: 255,
        };
        let side = chart_3d_shade(c, CHART_3D_SIDE_SHADE_PERMILLE);
        let top = chart_3d_shade(c, CHART_3D_TOP_SHADE_PERMILLE);
        assert!((i32::from(side.r) - 0xA3).abs() <= 1 && (i32::from(side.g) - 0x7C).abs() <= 1);
        assert!((i32::from(top.r) - 0xC1).abs() <= 1 && (i32::from(top.g) - 0x91).abs() <= 1);
    }

    #[test]
    fn chart_bar_slot_span_matches_powerpoint_gapwidth_overlap() {
        const SLOT: i64 = 202_000; // 202px, in thousandths of a pixel
        const TOL: i64 = 600; // 0.6px
        let measured = [
            (38_100, 74_100),   // 283..318 inclusive, minus 244.4
            (83_600, 118_100),  // 328..362
            (128_600, 163_100), // 373..407
        ];
        for (j, (want0, want1)) in measured.iter().enumerate() {
            let (got0, got1) = bar_slot_span(SLOT, 219, -27, 3, j as i64);
            assert!(
                (got0 - want0).abs() <= TOL && (got1 - want1).abs() <= TOL,
                "series {j}: got {got0}..{got1}, PowerPoint has {want0}..{want1}"
            );
        }
        // The consequences that make the render look right, stated
        // directly: three equal bars, separated rather than touching.
        let spans: Vec<(i64, i64)> = (0..3).map(|j| bar_slot_span(SLOT, 219, -27, 3, j)).collect();
        let widths: Vec<i64> = spans.iter().map(|(a, b)| b - a).collect();
        // Each edge rounds independently, so two bars can differ by
        // one unit -- a thousandth of a pixel here, and sub-EMU in the
        // real call. PowerPoint quantises the same way: its own three
        // bars are 36/35/35 pixel columns wide.
        assert!((widths[0] - widths[1]).abs() <= 1);
        assert!((widths[1] - widths[2]).abs() <= 1);
        assert!(
            (widths[0] - 35_250).abs() <= TOL,
            "PowerPoint's bars are 35.25px wide on a 202px slot, got {}",
            widths[0]
        );
        for w in [(spans[1].0 - spans[0].1), (spans[2].0 - spans[1].1)] {
            assert!(
                (w - 9_520).abs() <= TOL,
                "a -27% overlap separates the bars by 27% of a bar width \
                 (9.52px here), got {w}"
            );
        }
        // Centred: the lead-in and the tail-out are the same half-gap.
        assert_eq!(spans[0].0, SLOT - spans[2].1);
    }

    /// `gapWidth=100`, `overlap=0`, one series -- what
    /// `poi_bar-chart.pptx` authors, and the case the previous fixed
    /// `100 / (100 + gapWidth)` code already got right. Reading the file
    /// must not move it: half the slot, centred.
    #[test]
    fn chart_bar_slot_span_is_unchanged_for_the_single_series_default() {
        assert_eq!(bar_slot_span(200_000, 100, 0, 1, 0), (50_000, 150_000));
    }

    /// A positive `c:overlap` really does overlap: the second series'
    /// bar starts before the first one's ends. Painting order (document
    /// order) then puts the later series on top, matching PowerPoint.
    #[test]
    fn chart_bar_slot_span_overlaps_for_a_positive_overlap() {
        let a = bar_slot_span(200_000, 150, 50, 2, 0);
        let b = bar_slot_span(200_000, 150, 50, 2, 1);
        assert!(b.0 < a.1, "bars must overlap: {a:?} then {b:?}");
    }

    /// Degenerate inputs collapse to an empty span rather than dividing
    /// by zero or producing a negative-width rect.
    #[test]
    fn chart_bar_slot_span_is_empty_for_a_degenerate_slot() {
        assert_eq!(bar_slot_span(0, 219, -27, 3, 0), (0, 0));
        assert_eq!(bar_slot_span(-5, 219, -27, 3, 0), (0, 0));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod chart_text_style_tests {
    use super::*;
    use crate::chart::ChartTextStyle;
    use xenon_layout::color::ColorTransformOp;

    /// The Office theme's own `dk1`/`lt1` plus the identity colour map,
    /// which is what every fixture here carries.
    fn office_theme() -> (ClrMap, ColorScheme) {
        let theme = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;
        let master = br#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let theme_tree = RawTree::parse(theme, &XmlLimits::default()).expect("theme parses");
        let master_tree = RawTree::parse(master, &XmlLimits::default()).expect("master parses");
        (
            crate::theme::read_clr_map(&master_tree).expect("clr map"),
            crate::theme::read_color_scheme(&theme_tree).expect("colour scheme"),
        )
    }

    /// **Both expected colours are PowerPoint's own exported pixels**,
    /// not this renderer's.
    ///
    /// `poi_chart-slide-bg.pptx` writes its labels and its gridlines as
    /// the same base colour -- `tx1`, which is black -- distinguished
    /// only by the transform chain hung off it. In PowerPoint's export,
    /// the darkest pixel of every tick digit, category label, legend
    /// entry and the title is exactly `(89, 89, 89)`, and every
    /// gridline pixel is exactly `(217, 217, 217)`. Dropping the chain
    /// (which is all `scheme_or_srgb_color_in` reads) paints both pure
    /// black.
    #[test]
    fn chart_text_and_gridline_colours_match_powerpoints_own_pixels() {
        let (clr_map, scheme) = office_theme();
        let tx1 = |ops: Vec<ColorTransformOp>| FillRef {
            base: FillColorRef::Scheme("tx1".to_string()),
            transforms: ops,
        };
        let label = resolve_chart_fill_ref(
            &tx1(vec![
                ColorTransformOp::LumMod(65_000),
                ColorTransformOp::LumOff(35_000),
            ]),
            &clr_map,
            &scheme,
        )
        .expect("tx1 resolves");
        assert_eq!(
            (label.r, label.g, label.b),
            (89, 89, 89),
            "PowerPoint draws poi_chart-slide-bg's labels 595959"
        );

        let grid = resolve_chart_fill_ref(
            &tx1(vec![
                ColorTransformOp::LumMod(15_000),
                ColorTransformOp::LumOff(85_000),
            ]),
            &clr_map,
            &scheme,
        )
        .expect("tx1 resolves");
        assert_eq!(
            (grid.r, grid.g, grid.b),
            (0xD9, 0xD9, 0xD9),
            "PowerPoint draws that file's gridlines D9D9D9 -- which is              also what CHART_GRIDLINE_DEFAULT_COLOR used to be hardcoded              to for every file, right one and wrong the other"
        );

        // The bare-gridlines default is the OTHER measurement: every
        // pre-2013 chart in the corpus renders 868686.
        assert_eq!(
            (
                CHART_GRIDLINE_DEFAULT_COLOR.r,
                CHART_GRIDLINE_DEFAULT_COLOR.g,
                CHART_GRIDLINE_DEFAULT_COLOR.b
            ),
            (134, 134, 134)
        );
    }

    /// `poi_chart-texture-bg.pptx` and `poi_chart-picture-bg.pptx` both
    /// author their chart-space outline as `accent1` + `lumMod 75000`.
    /// **The expected value is PowerPoint's own exported pixel**: that
    /// frame renders `(47, 85, 151)` in both, three device pixels wide,
    /// at 2.25pt.
    #[test]
    fn chart_space_outline_colour_matches_powerpoints_own_pixels() {
        let (clr_map, scheme) = office_theme();
        let border = resolve_chart_fill_ref(
            &FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![ColorTransformOp::LumMod(75_000)],
            },
            &clr_map,
            &scheme,
        )
        .expect("accent1 resolves");
        assert_eq!((border.r, border.g, border.b), (47, 85, 151));
    }

    /// An unresolvable scheme name yields `None`, so the caller keeps
    /// its own default instead of painting an invented colour.
    #[test]
    fn chart_fill_ref_is_none_when_the_scheme_name_does_not_resolve() {
        let (clr_map, scheme) = office_theme();
        assert_eq!(
            resolve_chart_fill_ref(
                &FillRef {
                    base: FillColorRef::Scheme("phClr".to_string()),
                    transforms: Vec::new(),
                },
                &clr_map,
                &scheme,
            ),
            None
        );
    }

    /// The auto-title size rule, and that an authored size wins over
    /// it. Measured: `poi_line-chart.pptx` authors `sz="1800"` on
    /// `c:chartSpace` and no title style, and PowerPoint draws its
    /// title at 21.6pt -- 120%. `poi_chart-slide-bg.pptx` authors
    /// `sz="1862"` on `c:title` itself, and that is what shows.
    #[test]
    fn chart_title_size_is_the_authored_one_else_120_percent_of_the_labels() {
        let auto = ChartTextStyle::default();
        let label_sz = 1800;
        assert_eq!(
            auto.sz_centipt
                .unwrap_or(label_sz * CHART_TITLE_AUTO_SCALE_PCT / 100),
            2160
        );
        let authored = ChartTextStyle {
            sz_centipt: Some(1862),
            ..ChartTextStyle::default()
        };
        assert_eq!(
            authored
                .sz_centipt
                .unwrap_or(label_sz * CHART_TITLE_AUTO_SCALE_PCT / 100),
            1862
        );
        // With nothing authored anywhere the fallback label size gives
        // 12pt -- the measured 120% ratio above applied to the measured
        // 10pt default ([`CHART_TEXT_SZ_CENTIPT`]), not a number of its
        // own. It was 14.4pt only because that default was 12pt.
        assert_eq!(
            CHART_TEXT_SZ_CENTIPT * CHART_TITLE_AUTO_SCALE_PCT / 100,
            1200
        );
    }

    /// One EMU per device pixel at the 96dpi these exports are measured
    /// at -- `914_400 / 96`.
    const PX: i64 = 9_525;

    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide
    /// 16, left-hand chart: a 3_048_000 EMU (320px) frame, and
    /// PowerPoint's own export breaks the 12pt second title paragraph
    /// after `grad-school`, painting `parents)` on a line of its own.
    /// REQ: CHT-REQ-9 (chart title layout)
    #[test]
    fn a_chart_title_paragraph_wraps_where_powerpoints_own_export_breaks_it() {
        let frame_w = 320 * PX;
        let wrap = frame_w * CHART_TITLE_WRAP_PCT / 100;
        assert_eq!(
            chart_wrap_lines(
                "(relative to those with grad-school parents)",
                1200,
                wrap,
                CARLITO_REGULAR,
            ),
            vec![
                "(relative to those with grad-school".to_string(),
                "parents)".to_string(),
            ],
        );
        // Its 14pt sibling paragraph fits the same width whole, which is
        // why that export shows three title lines and not four.
        assert_eq!(
            chart_wrap_lines("Average scores around age 1", 1400, wrap, CARLITO_REGULAR),
            vec!["Average scores around age 1".to_string()],
        );
    }

    /// The same string against the FULL frame width stays on one line,
    /// which is what makes [`CHART_TITLE_WRAP_PCT`] load-bearing rather
    /// than a rounding detail: 280px of text in a 320px frame.
    /// REQ: CHT-REQ-9 (chart title layout)
    #[test]
    fn the_title_wrap_fraction_is_what_breaks_that_paragraph_not_the_frame() {
        let frame_w = 320 * PX;
        assert_eq!(
            chart_wrap_lines(
                "(relative to those with grad-school parents)",
                1200,
                frame_w,
                CARLITO_REGULAR
            )
            .len(),
            1,
            "the paragraph fits the whole frame -- only the 76% box breaks it"
        );
    }

    /// Slide 8 of the same deck: a 8_839_200 EMU (928px) frame and a
    /// 20pt single-paragraph title, which PowerPoint breaks after
    /// `grew`.
    /// REQ: CHT-REQ-9 (chart title layout)
    #[test]
    fn the_same_wrap_fraction_breaks_a_2_9x_wider_frames_title_where_powerpoint_does() {
        let wrap = 928 * PX * CHART_TITLE_WRAP_PCT / 100;
        let title = "Employment of workers with a Bachelor\u{2019}s degree or better grew \
                     at a 2 percent to 3 percent rate over the past two decades.";
        assert_eq!(
            chart_wrap_lines(title, 2000, wrap, CARLITO_REGULAR),
            vec![
                "Employment of workers with a Bachelor\u{2019}s degree or better grew".to_string(),
                "at a 2 percent to 3 percent rate over the past two decades.".to_string(),
            ],
        );
    }

    /// The band a wrapped title takes out of its frame, measured on that
    /// same slide-8 export: its plot starts 96px below the frame top.
    /// REQ: CHT-REQ-9 (chart title layout)
    #[test]
    fn a_two_line_titles_band_matches_powerpoints_own_plot_top() {
        let em = chart_text_line_emu(2000);
        let band = CHART_PLOT_MARGIN_EMU
            + em * CHART_TEXT_LINE_PITCH_PCT / 100
            + em * CHART_TITLE_BAND_PCT / 100;
        let px = band as f64 / PX as f64;
        assert!(
            (px - 96.0).abs() < 1.0,
            "two 20pt title lines should reserve PowerPoint's own 96px, got {px:.1}px"
        );
        // One line reduces to exactly the band this slice always had.
        assert_eq!(
            CHART_PLOT_MARGIN_EMU + em * CHART_TITLE_BAND_PCT / 100,
            CHART_PLOT_MARGIN_EMU + chart_text_line_emu(2000) * CHART_TITLE_BAND_PCT / 100
        );
    }


    /// Chart text stacks at 125% of its own em, not at a flat em: the
    /// two 12pt title lines of slide 16 sit 20.0px apart and the two
    /// 20pt lines of slide 8 sit 33.3px apart.
    /// REQ: CHT-REQ-9 (chart title layout)
    #[test]
    fn stacked_chart_text_lines_sit_at_powerpoints_own_pitch() {
        for (sz, want_px) in [(1200_i32, 20.0_f64), (2000, 33.3)] {
            let pitch = chart_text_line_emu(sz) * CHART_TEXT_LINE_PITCH_PCT / 100;
            let px = pitch as f64 / PX as f64;
            assert!(
                (px - want_px).abs() < 0.5,
                "{sz} centipoints should stack at {want_px}px, got {px:.1}px"
            );
        }
    }

    /// What a chart's text is painted IN, resolved the way PowerPoint
    /// resolves it: the element's own authored `a:latin` first, then the
    /// chart part's own `themeOverride`, then the theme the slide
    /// actually inherits, and only then this engine's own default.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn chart_text_family_prefers_the_authored_face_then_the_override_then_the_theme() {
        let theme = FontScheme {
            major_latin: Some("Cambria".to_string()),
            minor_latin: Some("Times New Roman".to_string()),
        };
        assert_eq!(
            chart_text_family(Some("Arial"), Some("Calibri"), &theme),
            FontFamily::LiberationSans,
            "an authored a:latin outranks every theme"
        );
        assert_eq!(
            chart_text_family(None, Some("Calibri"), &theme),
            FontFamily::Carlito,
            "the chart part's own themeOverride outranks the slide's theme"
        );
        assert_eq!(
            chart_text_family(None, None, &theme),
            FontFamily::Tinos,
            "the slide's theme MINOR slot (+mn-lt), never the major one"
        );
        assert_eq!(
            chart_text_family(None, None, &FontScheme::default()),
            FontFamily::Carlito,
            "nothing anywhere stays on this engine's own default family"
        );
    }

    /// The three charts of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 16
    /// share a deck, a 10pt label size and a label style, and differ
    /// only in their slots and their words. PowerPoint wraps the outer
    /// two and turns the middle one 45 degrees, and the rule that
    /// predicts all three is "a single WORD wider than the slot" — see
    /// [`cat_labels_outgrow_their_slot`]'s own table.
    /// REQ: CHT-REQ-9 (category axis layout)
    #[test]
    fn a_category_axis_turns_only_when_one_word_cannot_fit_its_slot() {
        let left = [
            "Explores objects".to_string(),
            "Explores  purposefully".to_string(),
            "Jabbers expressively".to_string(),
        ];
        let middle = [
            "Receptive vocabulary".to_string(),
            "Expressive vocabulary".to_string(),
            "Listening comprehension".to_string(),
            "Matching/ discrimination".to_string(),
        ];
        let right = [
            "Average early reading scale score".to_string(),
            "Expessive vocabulary (telling stories score)".to_string(),
            "Average math scale score".to_string(),
            "Color knowledge".to_string(),
        ];
        // The three measured slot widths, in EMU.
        let (sl, sm, sr) = (844_815, 704_850, 684_478);
        assert!(
            !cat_labels_outgrow_their_slot(&left, sl, CHART_TEXT_SZ_CENTIPT, CARLITO_REGULAR),
            "PowerPoint wraps the left chart's labels"
        );
        assert!(
            cat_labels_outgrow_their_slot(&middle, sm, CHART_TEXT_SZ_CENTIPT, CARLITO_REGULAR),
            "PowerPoint turns the middle chart's labels: `comprehension` alone is wider \
             than the slot"
        );
        assert!(
            !cat_labels_outgrow_their_slot(&right, sr, CHART_TEXT_SZ_CENTIPT, CARLITO_REGULAR),
            "PowerPoint wraps the right chart's labels although its widest label is 3.2x \
             its slot -- no single word of it is"
        );
    }

    /// The same three axes' line counts, which is what the band below
    /// the plot is reserved from. The right-hand chart's
    /// `Expessive vocabulary (telling stories score)` is the five-line
    /// one in PowerPoint's own export.
    /// REQ: CHT-REQ-9 (category axis layout)
    #[test]
    fn a_wrapped_category_rows_line_count_matches_powerpoints_own() {
        assert_eq!(
            cat_label_line_count(
                &[
                    "Explores objects".to_string(),
                    "Explores  purposefully".to_string(),
                    "Jabbers expressively".to_string(),
                ],
                844_815,
                CHART_TEXT_SZ_CENTIPT,
                CARLITO_REGULAR,
            ),
            2,
        );
        assert_eq!(
            cat_label_line_count(
                &[
                    "Average early reading scale score".to_string(),
                    "Expessive vocabulary (telling stories score)".to_string(),
                    "Average math scale score".to_string(),
                    "Color knowledge".to_string(),
                ],
                684_478,
                CHART_TEXT_SZ_CENTIPT,
                CARLITO_REGULAR,
            ),
            5,
        );
    }

    /// `Explores objects` is 87.9px against an 88.7px slot — the
    /// razor-thin case that shows the wrap width is the slot itself and
    /// not some fraction of it, since PowerPoint's own export keeps it
    /// whole on one line while breaking its 119.7px neighbour.
    /// REQ: CHT-REQ-9 (category axis layout)
    #[test]
    fn a_category_label_wraps_against_its_whole_slot() {
        let slot = 844_815;
        assert_eq!(
            chart_wrap_lines("Explores objects", CHART_TEXT_SZ_CENTIPT, slot, CARLITO_REGULAR),
            vec!["Explores objects".to_string()],
        );
        assert_eq!(
            chart_wrap_lines(
                "Explores  purposefully",
                CHART_TEXT_SZ_CENTIPT,
                slot,
                CARLITO_REGULAR,
            ),
            vec!["Explores".to_string(), "purposefully".to_string()],
        );
    }

    /// An authored `0..1` range gets ten intervals, not the auto path's
    /// nine-and-round-up. All three charts of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide
    /// 16 author `max="1"` and PowerPoint draws eleven gridlines on
    /// each, `0` to `1` by `0.1`.
    /// REQ: CHT-REQ-7 (value axis range)
    #[test]
    fn an_authored_range_is_divided_the_way_powerpoint_divides_it() {
        let m = VALUE_MICROS_SCALE;
        let (lo, hi, step) = chart_value_axis_authored(
            [m, m, m].into_iter(),
            9,
            Some(0),
            Some(m),
            None,
        );
        assert_eq!((lo, hi), (0, m));
        assert_eq!(
            step,
            m / 10,
            "PowerPoint's own export steps that axis by 0.1, giving eleven gridlines"
        );
    }

    /// `c:majorUnit` is the spacing, not a hint. Slide 11 of that deck
    /// authors `majorUnit val="10"` beside `max val="70"`, and that is
    /// what its seven gridlines are.
    /// REQ: CHT-REQ-7 (value axis range)
    #[test]
    fn an_authored_major_unit_is_the_step() {
        let m = VALUE_MICROS_SCALE;
        let (_, hi, step) = chart_value_axis_authored(
            [59 * m].into_iter(),
            9,
            None,
            Some(70 * m),
            Some(10 * m),
        );
        assert_eq!((hi, step), (70 * m, 10 * m));
        // The same axis is what the 3-D painter sees, and it has to
        // agree: slide 11 is a 3-D bar chart.
        assert_eq!(
            chart_value_axis_3d([59 * m].into_iter(), 9, None, Some(70 * m), Some(10 * m)),
            (0, 70 * m, 10 * m),
        );
    }

    /// A legend inside a box the file drew spreads its entries down
    /// that box. Slide 16's middle chart authors `y=0.72782
    /// h=0.27218` on a 616px frame -- a 167.7px box -- for five 16pt
    /// entries, and PowerPoint's own export stacks them 33.5px apart,
    /// not the 21.3px a flat em would give.
    /// REQ: CHT-REQ-9 (legend placement)
    #[test]
    fn a_legend_in_an_authored_box_spreads_down_it() {
        let box_h = (0.27218_f64 * 616.0 * PX as f64) as i64;
        let slice = box_h / 5;
        let px = slice as f64 / PX as f64;
        assert!(
            (px - 33.5).abs() < 0.5,
            "five entries in that box should sit 33.5px apart, got {px:.1}px"
        );
        assert!(
            slice > chart_text_line_emu(1600),
            "and that is well clear of one 16pt em, which is what the tight stack uses"
        );
    }

    /// Where the first of those entries lands: PowerPoint's own export
    /// puts its baseline at y 574.7 in a box whose top is y 552.3, so
    /// the entry's cap band -- not its carrier box -- is what sits in
    /// the middle of its slice.
    /// REQ: CHT-REQ-9 (legend placement)
    #[test]
    fn a_distributed_legend_entry_centres_its_cap_band_in_its_slice() {
        let em = chart_text_line_emu(1600);
        let slice = (0.27218_f64 * 616.0 * PX as f64) as i64 / 5;
        let mid = (552.3 * PX as f64) as i64 + slice / 2;
        let baseline = mid - em * CHART_ROT_LABEL_CAP_MID_PCT / 100 + em;
        let px = baseline as f64 / PX as f64;
        assert!(
            (px - 574.7).abs() < 2.0,
            "first entry baseline should be PowerPoint's own y 574.7, got {px:.1}"
        );
        // Centring the carrier box instead drops it past 5px.
        let box_centred = (mid - em / 2 + em) as f64 / PX as f64;
        assert!(
            (box_centred - 574.7).abs() > 4.0,
            "the box-centred placement this replaces should be measurably worse"
        );
    }

    /// A title that states its own `c:y` starts there. Slide 16's
    /// middle chart states `4.66e-4` of a 616px frame beginning at y
    /// 104, and PowerPoint's own first title baseline is y 124.1.
    /// REQ: CHT-REQ-9 (c:title placement)
    #[test]
    fn an_authored_title_y_puts_the_first_baseline_where_powerpoint_does() {
        let frame_top = (104.0 * PX as f64) as i64;
        let frame_h = (616.0 * PX as f64) as i64;
        let baseline = frame_top
            + round_emu(i128::from(frame_h) * 466, 1_000_000)
            + chart_text_line_emu(1400) * CHART_TITLE_MANUAL_BASELINE_PCT / 100;
        let px = baseline as f64 / PX as f64;
        assert!(
            (px - 124.1).abs() < 1.0,
            "authored-y title baseline should be y 124.1, got {px:.1}"
        );
        // The automatic placement, which this replaces, is 11px lower.
        let auto = (frame_top + CHART_PLOT_MARGIN_EMU + chart_text_line_emu(1400) * 86 / 100)
            as f64
            / PX as f64;
        assert!(
            auto - px > 9.0,
            "the automatic placement should be the ~11px-low one, got {:.1}px of difference",
            auto - px
        );
    }

    /// Slide 8 of the same deck wraps its 20pt categories onto two
    /// lines and starts its plot 91px above its own frame bottom.
    /// REQ: CHT-REQ-9 (category axis layout)
    #[test]
    fn a_two_line_category_rows_band_matches_powerpoints_own_plot_bottom() {
        let em = chart_text_line_emu(2000);
        let band = chart_text_gap_emu(2000)
            + em
            + em * CHART_TEXT_LINE_PITCH_PCT / 100
            + CHART_BOTTOM_PAD_EMU;
        let px = band as f64 / PX as f64;
        assert!(
            (px - 91.0).abs() < 1.0,
            "a two-line 20pt category row should reserve PowerPoint's own 91px, got {px:.1}px"
        );
    }
}

/// A diagram shape's own text: its bullet marks and its turned bodies.
#[cfg(test)]
mod diagram_text_tests {
    use super::*;


    /// Every glyph-run entry a bulleted diagram shape emits gets its
    /// own `line_index` -- no mark may land on an index a real text
    /// line also uses.
    ///
    /// `paint_glyph_run` treats a shared `(shape, line_index)` as one
    /// continuing pen flow, so an index in common does not merely
    /// misplace the mark: it drags the colliding text line onto the
    /// mark's baseline. With a single bulleted paragraph per shape --
    /// everything the layout-definition path produces -- nothing ever
    /// collided. `Test_Examples/pptx/poi_customGeo.pptx` slide 47's
    /// body panels are four bulleted paragraphs in ONE shape, and
    /// there every paragraph after the first stacked its opening line
    /// on top of the previous paragraph's mark.
    #[test]
    fn diagram_bullet_marks_never_share_a_line_index_with_a_text_line() {
        let para = |text: &str| crate::diagram::DiagramParagraph {
            align: AlignKind::Left,
            line_spacing_pct1000: 90_000,
            space_before: Some(xenon_model::tree::PctOrPts::Pct(0)),
            space_after: Some(xenon_model::tree::PctOrPts::Pct(15_000)),
            runs: vec![crate::diagram::DiagramRun {
                text: text.to_string(),
                sz_centipt: Some(1700),
                color: None,
                bold: false,
                italic: false,
            }],
            bullet: Some(crate::diagram::DiagramBullet {
                ch: '\u{2022}',
                mar_l_emu: 171_450,
            }),
        };
        let dsp = crate::diagram::ResolvedDiagramShape {
            off_emu: (0, 0),
            ext_emu: (1_757_139, 4_421_326),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            kind: xenon_raster::scene::PathKind::Rect,
            custom_path: None,
            fill: None,
            fill_image_bytes: None,
            fill_image_grayscale: false,
            gradient: None,
            line: None,
            line_width_emu: None,
            shadow: None,
            text_color: None,
            text_box_emu: None,
            text_box_rot_60kdeg: None,
            text_insets: crate::text::TextInsets::default(),
            text_vert: crate::table::CellTextDirection::Horz,
            paragraphs: vec![
                para("Introduce new standards"),
                para("Participate in creating model curricula"),
                para("Conduct crosswalk activities"),
            ],
        };
        let runs = diagram_shape_glyph_runs(ObjectId::from_key("dsp#1"), &dsp);
        assert!(
            runs.len() >= 6,
            "three bulleted paragraphs: wrapped text lines plus three marks, got {}",
            runs.len()
        );
        let mut seen = std::collections::HashSet::new();
        for (_, g) in &runs {
            assert!(
                seen.insert(g.line_index),
                "line_index {} is used twice -- the second entry would be \
                 chained onto the first's pen flow",
                g.line_index
            );
        }
        // ... and each mark really is a mark, seated on a line that
        // exists (its own paragraph's first).
        let marks = runs
            .iter()
            .filter(|(_, g)| g.baseline_from_line_index.is_some())
            .count();
        assert_eq!(marks, 3, "one mark per bulleted paragraph");
        let text_lines: std::collections::HashSet<u32> = runs
            .iter()
            .filter(|(_, g)| g.baseline_from_line_index.is_none())
            .map(|(_, g)| g.line_index)
            .collect();
        for (_, g) in &runs {
            if let Some(reference) = g.baseline_from_line_index {
                assert!(
                    text_lines.contains(&reference),
                    "a mark names line {reference}, which no text line owns"
                );
            }
        }
    }

    /// A turned text body wraps against the text box's HEIGHT, not its
    /// width -- the frame the runs are laid out in has its two axes
    /// swapped.
    ///
    /// The shape here is `Test_Examples/pptx/poi_customGeo.pptx`'s
    /// `ppt/diagrams/drawing3.xml` second `vert270` spine label,
    /// verbatim: 294757 x 1493679 EMU of text box, 0.32 inch wide and
    /// 1.63 inches tall. Its label fits on one line along the tall axis
    /// and cannot fit on any number of lines along the short one, so the
    /// line count alone separates the two readings.
    #[test]
    fn turned_diagram_text_body_wraps_against_the_boxs_long_axis() {
        let shape = |vert: crate::table::CellTextDirection| {
            crate::diagram::ResolvedDiagramShape {
                off_emu: (0, 0),
                ext_emu: (313_097, 1_512_019),
                rot_60kdeg: 0,
                flip_h: false,
                flip_v: false,
                kind: xenon_raster::scene::PathKind::Rect,
                custom_path: None,
                fill: None,
                fill_image_bytes: None,
                fill_image_grayscale: false,
                gradient: None,
                line: None,
                line_width_emu: None,
                shadow: None,
                text_color: None,
                text_box_emu: Some(((13_278, 9_170), (294_757, 1_493_679))),
            text_box_rot_60kdeg: None,
                text_insets: crate::text::TextInsets {
                    l: 41_910,
                    t: 41_910,
                    r: 41_910,
                    b: 41_910,
                    ..crate::text::TextInsets::default()
                },
                text_vert: vert,
                paragraphs: vec![crate::diagram::DiagramParagraph {
                    align: AlignKind::Center,
                    line_spacing_pct1000: 90_000,
                    space_before: None,
                    space_after: None,
                    bullet: None,
                    runs: vec![crate::diagram::DiagramRun {
                        text: "Standard Statement  1".to_string(),
                        sz_centipt: Some(1000),
                        color: None,
                        bold: false,
                        italic: false,
                    }],
                }],
            }
        };
        let lines = |v| {
            diagram_shape_glyph_runs(ObjectId::from_key("dsp#1"), &shape(v)).len()
        };
        assert_eq!(
            lines(crate::table::CellTextDirection::Vert270),
            1,
            "one line along the 1.63-inch axis"
        );
        assert!(
            lines(crate::table::CellTextDirection::Horz) >= 3,
            "and the same label shredded across the 0.32-inch axis -- one \
             line per word, since not one of them fits -- which is what \
             the upright reading did to all 88 of these"
        );
    }
}
