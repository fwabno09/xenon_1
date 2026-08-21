//! Per-shape image-bytes resolution (SPEC-17 MEDIA-REQ-1's raster-image
//! row, promoted from "not decoded" to "decoded" for PNG, then JPEG,
//! across two rounds — `docs/decisions/media-intake-001-png-raster-decode.md`
//! and `docs/decisions/media-intake-002-jpeg-raster-decode.md`): for
//! every `p:pic` shape, resolve its own `a:blip@r:embed` relationship id
//! to the target media part's raw, **still-encoded** bytes. Decode/paint
//! is entirely `xenon-raster`'s own job (`xenon_raster::image::
//! decode_png` tried first, `xenon_raster::image::decode_jpeg` as
//! fallback on PNG failure, both called at paint time inside
//! `xenon_raster::render`'s own images-aware entry point) — the same
//! "resolve bytes here, decode/paint at the raster layer" split
//! `xenon_core::text`/`xenon_layout::shape` already establish for glyph
//! outlines (a shaped run's own EMU-space advances are resolved in
//! `xenon-core`; the actual font-outline-to-path extraction happens in
//! `xenon-raster::glyph`, called from `xenon-raster::render`).
//!
//! **Deliberately narrow first slice**: only `p:pic` shapes with a
//! resolvable (internal, navigable) `a:blip@r:embed` are resolved —
//! `a:blip@r:link` (externally-linked media) is never fetched
//! (MEDIA-REQ-6, [`xenon_model::tree::Picture::image_link`]'s own doc
//! comment), and no image *format* is validated or dispatched on here
//! at all: every `p:pic`'s raw bytes are resolved identically regardless
//! of whether the target is actually a PNG, a JPEG, or something else —
//! the raster layer now attempts PNG then JPEG, still failing closed on
//! anything neither format recognizes (see that module's own doc
//! comment).

use xenon_layout::color::ResolvedColor;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::rels::VML_DRAWING_RELATIONSHIP_TYPE;
use xenon_model::tree::{GraphicFrame, Picture, Shape, ShapeNode, ShapeTree, SrcRect};
use xenon_raster::backend::{
    BgFillRect as RasterBgFillRect, BgTileInfo as RasterBgTileInfo, Duotone as RasterDuotone,
    ImageCrop, Rgba8,
};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

use xenon_layout::math::round_emu;

use crate::theme::{
    bg_blip_fill, bg_blip_fill_fill_rect, bg_blip_fill_tile, bg_style_ref,
    bg_style_slot_blip_duotone, bg_style_slot_blip_embed, bg_style_slot_blip_fill_rect,
    bg_style_slot_blip_tile, ole_fallback_blip_rid, run_blip_fill_rid, run_blip_fill_tiled,
    shape_blip_fill_grayscl, shape_blip_fill_rid, shape_blip_fill_stretch_rect, BgFillRect,
    BgTileInfo, ClrMap, ColorScheme, ResolvedDuotone,
};
use crate::vml::vml_preview_relid;

/// [`SrcRect`] (`xenon-model`'s own mined `p:blipFill/a:srcRect`) plus a
/// `p:pic`'s own mined [`Picture::grayscale`] bit -> [`ImageCrop`]
/// (`xenon-raster`'s own backend-agnostic per-instance paint-parameter
/// shape — crop and the color-transform flag are siblings in that one
/// struct, [`ImageCrop`]'s own doc comment), field-by-field — the same
/// "convert once, at the caller boundary" posture [`ImageCrop`]'s own doc
/// comment already names relative to this exact type (`xenon-raster` sits
/// below `xenon-model` in the locked layering, ARCH-REQ-1, and cannot
/// depend on it directly).
fn to_image_crop(src_rect: SrcRect, grayscale: bool) -> ImageCrop {
    ImageCrop {
        l_pct1000: src_rect.l_pct1000,
        t_pct1000: src_rect.t_pct1000,
        r_pct1000: src_rect.r_pct1000,
        b_pct1000: src_rect.b_pct1000,
        grayscale,
    }
}

/// [`to_image_crop`]'s own sibling for the background `a:tile` case:
/// [`crate::theme::BgTileInfo`] (this crate's own "read verbatim from the
/// XML" shape) -> [`xenon_raster::backend::BgTileInfo`] (the raster
/// crate's own identically-shaped, identically-named paint-parameter
/// copy) — a plain field-by-field copy, since both types already agree
/// on units (Pct1000 for `sx`/`sy`, EMU for `tx`/`ty`); nothing to
/// convert, only the crate boundary to cross.
fn to_bg_tile_info(info: BgTileInfo) -> RasterBgTileInfo {
    RasterBgTileInfo {
        sx_pct1000: info.sx_pct1000,
        sy_pct1000: info.sy_pct1000,
        tx_emu: info.tx_emu,
        ty_emu: info.ty_emu,
    }
}

/// [`to_bg_tile_info`]'s own sibling for the background `a:stretch/
/// a:fillRect` case: [`crate::theme::BgFillRect`] (this crate's own "read
/// verbatim from the XML" shape) -> [`xenon_raster::backend::BgFillRect`]
/// (the raster crate's own identically-shaped, identically-named paint-
/// parameter copy) — a plain field-by-field copy, both types already
/// agreeing on units (Pct1000 for every field), nothing to convert, only
/// the crate boundary to cross.
fn to_bg_fill_rect(info: BgFillRect) -> RasterBgFillRect {
    RasterBgFillRect {
        l_pct1000: info.l_pct1000,
        t_pct1000: info.t_pct1000,
        r_pct1000: info.r_pct1000,
        b_pct1000: info.b_pct1000,
    }
}

/// [`to_bg_fill_rect`]'s own sibling for the `a:blip/a:duotone` case:
/// [`crate::theme::ResolvedDuotone`] (this crate's own fully-resolved
/// two-endpoint shape, all `phClr` substitution and every color-transform
/// op already applied) -> [`RasterDuotone`] (the raster crate's own
/// identically-shaped paint-parameter copy) — a plain field-by-field
/// copy across the crate boundary, both endpoints already plain 8-bit
/// sRGB + alpha, nothing left to resolve or convert.
fn to_duotone(d: ResolvedDuotone) -> RasterDuotone {
    let to_rgba = |c: ResolvedColor| Rgba8 {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    };
    RasterDuotone {
        color1: to_rgba(d.color1),
        color2: to_rgba(d.color2),
    }
}

/// Resolve every `p:pic` shape's own raw (still-encoded) image bytes,
/// recursing into groups (same convention as
/// [`crate::shape_kind::slide_unpaintable_ids`]). A shape with no
/// `image_rel`, an unresolvable/dangling/external-mode rel, or a target
/// part that isn't actually present in the package contributes no
/// entry — never fabricated placeholder bytes.
#[must_use]
pub fn resolve_slide_images(
    tree: &ShapeTree,
    package: &Package,
    part_name: &str,
) -> Vec<(ObjectId, Vec<u8>, ImageCrop)> {
    let mut out = Vec::new();
    collect_images(&tree.shapes, package, part_name, &mut out);
    out
}

fn collect_images(
    nodes: &[ShapeNode],
    package: &Package,
    part_name: &str,
    out: &mut Vec<(ObjectId, Vec<u8>, ImageCrop)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Picture(pic) => {
                if let Some(bytes) = resolve_picture_bytes(pic, package, part_name) {
                    out.push((pic.id, bytes, to_image_crop(pic.src_rect, pic.grayscale)));
                }
            }
            ShapeNode::Shape(s) => {
                if let Some(bytes) = resolve_shape_blip_fill_bytes(s, package, part_name) {
                    // A shape's own direct `a:blipFill` has no modeled
                    // `a:srcRect` at this layer yet (`Shape` carries no
                    // `src_rect` field -- only `Picture` does); no crop
                    // here, not a fabricated one, matches the module's
                    // own "narrow first slice" posture. `a:grayscl` (if
                    // any) is still read, the same [`shape_blip_fill_rid`]
                    // `UnknownBag`-scanning mechanism `s.sp_pr`'s own
                    // `a:blipFill` already goes through for the embed rid.
                    let grayscale = s
                        .sp_pr
                        .as_ref()
                        .is_some_and(|sp_pr| shape_blip_fill_grayscl(&sp_pr.unknown));
                    // `a:stretch/a:fillRect`, folded into the crop rather
                    // than plumbed as a second, destination-side concept
                    // -- see [`fill_rect_as_crop`]'s own doc comment for
                    // the equivalence and the algebra.
                    let crop = s
                        .sp_pr
                        .as_ref()
                        .and_then(|sp_pr| shape_blip_fill_stretch_rect(&sp_pr.unknown))
                        .and_then(fill_rect_as_crop)
                        .unwrap_or(ImageCrop::NONE);
                    out.push((s.id, bytes, ImageCrop { grayscale, ..crop }));
                }
            }
            ShapeNode::GraphicFrame(gf) => {
                // ECMA-376 Part 3 MCE: an OLE frame's own `mc:Fallback`
                // picture is what a consumer that cannot activate the
                // object must render -- and what real PowerPoint paints.
                // See `crate::theme::ole_fallback_blip_rid`'s own doc
                // comment; a frame with no such fallback contributes no
                // entry here and keeps SPEC-17's placeholder hatch.
                if let Some(bytes) = resolve_ole_fallback_pic_bytes(gf, package, part_name) {
                    out.push((gf.id, bytes, ImageCrop::NONE));
                }
            }
            ShapeNode::Group(g) => collect_images(&g.children, package, part_name, out),
            ShapeNode::Connector(_) => {}
        }
    }
}

/// [`resolve_slide_images`]'s own RUN-level sibling: `a:rPr/a:blipFill`
/// (WordArt picture/texture text fill — a picture painted *through* a
/// run's own glyph outlines as a clip region, e.g. `Test_Examples/pptx/
/// lo_oox_tdf139618_WordArtBitmapFill.pptx`'s confetti-textured "Happy
/// Birthday" WordArt). Returns `(shape id, paragraph index, run index, raw
/// still-encoded image bytes, tiled)` — the same `(shape_id,
/// paragraph_index, run_index)` triple `crate::text::
/// resolve_slide_run_styles`'s own `ResolvedRunStyle` entries already key
/// on, so a caller can join this onto [`crate::text::ResolvedTextRun`] the
/// identical way. Same descent convention as [`resolve_slide_images`]
/// (groups recursed into); only [`ShapeNode::Shape`] is scanned — a
/// `p:cxnSp`/`p:pic`/`p:graphicFrame` never carries an `a:txBody` with
/// runs of its own. A run with no direct `a:blipFill`, an `r:link`-only
/// blip, a dangling/self-loop/external-mode rel, or a resolved target part
/// the package doesn't actually contain contributes no entry — never
/// fabricated bytes, same posture [`resolve_slide_images`] already has.
#[must_use]
pub fn resolve_slide_run_texture_fills(
    tree: &ShapeTree,
    package: &Package,
    part_name: &str,
) -> Vec<(ObjectId, u32, u32, Vec<u8>, bool)> {
    let mut out = Vec::new();
    collect_run_texture_fills(&tree.shapes, package, part_name, &mut out);
    out
}

fn collect_run_texture_fills(
    nodes: &[ShapeNode],
    package: &Package,
    part_name: &str,
    out: &mut Vec<(ObjectId, u32, u32, Vec<u8>, bool)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) => {
                let Some(body) = &s.body else { continue };
                for (p_idx, para) in body.paragraphs.iter().enumerate() {
                    for (r_idx, run) in para.runs.iter().enumerate() {
                        let Some(r_pr) = &run.r_pr else { continue };
                        let Some(rid) = run_blip_fill_rid(&r_pr.unknown) else {
                            continue;
                        };
                        let Some(bytes) = resolve_embed_bytes(package, part_name, &rid) else {
                            continue;
                        };
                        let (Ok(p_idx), Ok(r_idx)) = (u32::try_from(p_idx), u32::try_from(r_idx))
                        else {
                            continue;
                        };
                        out.push((s.id, p_idx, r_idx, bytes, run_blip_fill_tiled(&r_pr.unknown)));
                    }
                }
            }
            ShapeNode::Group(g) => collect_run_texture_fills(&g.children, package, part_name, out),
            ShapeNode::Connector(_) | ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// [`resolve_slide_images`]'s own sibling for the OLE/embedded-object
/// legacy-VML preview case (`xenon_core::vml`'s own module doc comment
/// has the full mechanism): every `ShapeNode::GraphicFrame` on this slide
/// whose own [`xenon_model::tree::GraphicFrame::ole_spid`] is `Some` AND
/// whose slide authors a `vmlDrawing` relationship whose own VML part
/// authors a `<v:shape id="spid">/<v:imagedata o:relid="…">` that itself
/// resolves — through the VML part's OWN separate rels file — to a media
/// part actually present in the package.
///
/// Returned in the exact same `(ObjectId, Vec<u8>, ImageCrop)` shape
/// [`resolve_slide_images`] already returns its own `p:pic` bytes in
/// (`ImageCrop::NONE` always — a VML legacy preview authors no
/// `a:srcRect`/grayscale of its own to carry), so a caller can simply
/// `extend` this straight into that same list: `xenon_raster::render::
/// paint_scene`'s own `images` lookup then finds real bytes for exactly
/// the OLE frames this resolves a preview for, painting them the same way
/// a `p:pic` paints instead of falling through to `xenon_raster::
/// placeholder::ole_object_placeholder`'s deterministic grid tile (that
/// placeholder stays the correct paint for every OLE frame this function
/// finds nothing for — a genuinely-no-preview frame, or one this reader's
/// own disclosed narrow VML scope does not reach).
///
/// One `vmlDrawing` relationship is looked up once per slide (real
/// fixtures author at most one per slide, shared across every OLE frame
/// that slide has), not once per frame — a slide with no `vmlDrawing`
/// relationship at all (no OLE content, or every OLE frame on it predates
/// PowerPoint ever writing one) short-circuits before touching a single
/// `GraphicFrame`.
#[must_use]
pub fn resolve_slide_ole_preview_images(
    tree: &ShapeTree,
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Vec<(ObjectId, Vec<u8>, ImageCrop)> {
    let mut out = Vec::new();
    let Some(vml_part_name) = package
        .rel_graph()
        .edges_from(part_name)
        .into_iter()
        .find(|e| e.type_uri == VML_DRAWING_RELATIONSHIP_TYPE)
        .and_then(|e| e.navigable_target())
    else {
        return out;
    };
    let Some(vml_tree) = package.part(vml_part_name).and_then(|p| p.xml(xml_limits).ok()) else {
        return out;
    };
    collect_ole_preview_images(&tree.shapes, package, vml_part_name, vml_tree, &mut out);
    out
}

fn collect_ole_preview_images(
    nodes: &[ShapeNode],
    package: &Package,
    vml_part_name: &str,
    vml_tree: &RawTree,
    out: &mut Vec<(ObjectId, Vec<u8>, ImageCrop)>,
) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                let Some(spid) = gf.ole_spid.as_deref() else {
                    continue;
                };
                let Some(relid) = vml_preview_relid(vml_tree, spid) else {
                    continue;
                };
                if let Some(bytes) = resolve_embed_bytes(package, vml_part_name, &relid) {
                    out.push((gf.id, bytes, ImageCrop::NONE));
                }
            }
            ShapeNode::Group(g) => {
                collect_ole_preview_images(&g.children, package, vml_part_name, vml_tree, out);
            }
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// A shape's own direct `p:spPr/a:blipFill/a:blip@r:embed`
/// ([`shape_blip_fill_rid`]) resolved to the target media part's raw,
/// still-encoded bytes — [`resolve_picture_bytes`]'s own `p:sp` sibling
/// (a `p:sp` with `a:blipFill` is the "photo used as a shape's own fill"
/// pattern, e.g. a picture cropped to a circle: `prstGeom="ellipse"` +
/// `a:blipFill` rather than a dedicated `p:pic`). Same `None` cases: no
/// `p:spPr` at all, no direct `a:blipFill`, an `r:link`-only blip, a
/// dangling/self-loop/external-mode rel, or a resolved target part the
/// package doesn't actually contain.
fn resolve_shape_blip_fill_bytes(
    shape: &Shape,
    package: &Package,
    part_name: &str,
) -> Option<Vec<u8>> {
    let sp_pr = shape.sp_pr.as_ref()?;
    let rid = shape_blip_fill_rid(&sp_pr.unknown)?;
    let target = package
        .rel_graph()
        .edge(part_name, &rid)?
        .navigable_target()?;
    let media_part = package.part(target)?;
    Some(media_part.bytes().to_vec())
}

/// A `p:graphicFrame`'s own `mc:Fallback` picture
/// ([`crate::theme::ole_fallback_blip_rid`]) resolved to the target media
/// part's raw, still-encoded bytes -- [`resolve_picture_bytes`]'s own
/// `p:graphicFrame` sibling. Restricted to frames whose own
/// `a:graphicData@uri` is exactly
/// [`crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI`]: that is the one
/// graphic kind SPEC-17 routes to a placeholder paint today, so it is the
/// one this reader can improve on without silently changing what any
/// other `GraphicFrame` sub-kind (chart, diagram, table) renders. Same
/// `None` cases as every other blip resolution here: no fallback, a
/// fallback that is not a picture, an `r:link`-only blip, a dangling/
/// self-loop/external-mode rel, or a resolved target part the package
/// doesn't actually contain.
fn resolve_ole_fallback_pic_bytes(
    frame: &GraphicFrame,
    package: &Package,
    part_name: &str,
) -> Option<Vec<u8>> {
    if !frame
        .graphic_ref
        .as_ref()
        .is_some_and(|r| r.uri == crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI)
    {
        return None;
    }
    let rid = ole_fallback_blip_rid(&frame.unknown)?;
    resolve_embed_bytes(package, part_name, &rid)
}

/// `pic`'s own `a:blip@r:embed` -> the target media part's raw bytes,
/// via the same `(source part, rel id)` rel-graph lookup
/// `xenon-model`'s own IO-A1 navigation already provides
/// ([`Package::rel_graph`]'s `edge`/`navigable_target`) — `None` on no
/// `image_rel` at all, a dangling/self-loop/external-mode edge
/// (`navigable_target` itself already excludes those), or a resolved
/// target part name the package doesn't actually contain.
fn resolve_picture_bytes(pic: &Picture, package: &Package, part_name: &str) -> Option<Vec<u8>> {
    let rid = pic.image_rel.as_deref()?;
    resolve_embed_bytes(package, part_name, rid)
}

/// The shared `(source part name, rel id)` -> target media part's raw
/// bytes lookup both [`resolve_picture_bytes`] and
/// [`resolve_slide_background_image`] reduce to — factored out once two
/// real call sites needed the identical `rel_graph().edge().
/// navigable_target()` -> `package.part().bytes()` chain, rather than
/// duplicating it a second time.
pub(crate) fn resolve_embed_bytes(package: &Package, part_name: &str, rid: &str) -> Option<Vec<u8>> {
    let target = package
        .rel_graph()
        .edge(part_name, rid)?
        .navigable_target()?;
    let media_part = package.part(target)?;
    Some(media_part.bytes().to_vec())
}

/// SPEC-04's own background chain (`crate::theme::resolve_slide_
/// background`'s own doc comment: "slide `p:bg` -> layout `p:bg` ->
/// master `p:bg` -> default"), applied to a `p:bg/p:bgPr/a:blipFill`
/// picture fill instead of that function's own solid-color-only
/// resolution: the first level (slide, then layout, then master) whose
/// own `p:bgPr` declares a `blipFill` **and** whose `a:blip@r:embed`
/// resolves through that level's own rel graph to a media part actually
/// present in the package wins — a level with a `blipFill` present but
/// an unresolvable/external/dangling rel is skipped, falling through to
/// the next level, same "`None` at this level -> try the next" chain
/// posture [`crate::theme::resolve_bg_full`] already has for the solid-
/// color category.
///
/// **Independent of, not integrated with,
/// [`crate::theme::resolve_slide_background`]'s own solid-color chain**:
/// the two walk the same three levels in the same order but resolve
/// completely separately. A slide whose own `p:bg` is a `blipFill` (so
/// `resolve_slide_background`'s solid-color reader finds nothing at the
/// slide level and, by that function's own existing behavior, falls
/// through to the layout's/master's own color) can therefore end up with
/// *both* a resolved background image here *and* a resolved, layout/
/// master-sourced solid background color from that other chain at the
/// same time; [`crate::render::resolve_slide_scene_with_theme`] paints
/// the image, when present, as the base layer *instead of* the solid
/// color (never both — see that function's own doc comment). Making a
/// real, present `p:bg` at any fill kind fully block color inheritance
/// the way ECMA-376 actually specifies (regardless of whether *this*
/// codebase's resolver recognizes that fill kind) is a pre-existing,
/// separate gap this addition does not take on.
///
/// **`a:tile` now read, still `tl`-alignment/no-`flip` only**: the
/// returned bytes are paired with an [`Option<xenon_raster::backend::
/// BgTileInfo>`] (`crate::theme::bg_blip_fill_tile`, read from the exact
/// same winning level's own `blipFill` this function already found the
/// image bytes at — never a different level's tile info, which would
/// pair, say, the slide's own image with the master's own leftover tile
/// parameters). `Some` when that level's `blipFill` authors `a:tile`
/// (the child this function's own real-file target,
/// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1, actually authors);
/// `None` for `a:stretch` or an absent fill-mode child — ECMA's own
/// stated default for that case is stretch-to-fill anyway, so `None`
/// here correctly keeps this crate's pre-existing, unconditional
/// full-canvas-stretch paint behavior (`xenon_raster::render::
/// paint_scene`'s own doc comment). When tile info *is* `Some`, the
/// paint step still only implements `algn="tl"` (both ECMA's own default
/// and this real fixture's own authored value) and ignores `flip` —
/// [`crate::theme::BgTileInfo`]'s own doc comment has the full,
/// disclosed scope account. Rotation-aware background placement
/// (`rotWithShape`) is still not read or honored at all, same as before.
///
/// **`p:bgRef` style-matrix indirection to a `blipFill` entry, this
/// run**: ECMA's `EG_BackgroundProperties` choice means a level's own
/// `p:bg` is *either* `p:bgPr` (the direct-color/direct-blip case this
/// function already covered) *or* `p:bgRef` (a style-matrix index,
/// `crate::theme::bg_style_ref`), never both — so at each of the same
/// three levels, when [`bg_blip_fill`] finds nothing (because that
/// level's own `p:bg`, if any, is a `bgRef` rather than a `bgPr`, or is
/// absent entirely), this now also tries `bg_style_ref` + the theme's
/// own resolved `a:fillStyleLst`/`a:bgFillStyleLst` entry
/// (`crate::theme::bg_style_slot_blip_embed`/`bg_style_slot_blip_tile`,
/// SPEC-04's "1000-offset `bgFillStyleLst`" convention) before moving on
/// to the next level — same per-level "first thing that resolves wins"
/// posture, just two ways to resolve at a given level now instead of
/// one. Confirmed against `Test_Examples/pptx/lo_sd_tdf123684.pptx`:
/// slide1/layout1 have no `p:bg` of their own at all, master1's is
/// `<p:bgRef idx="1003"><a:schemeClr val="bg2"/></p:bgRef>`, and
/// theme1's own `a:bgFillStyleLst`'s third entry (`1003 - 1000`) is an
/// `a:blipFill` — real PowerPoint paints that image as the slide's
/// background; before this addition, `resolve_slide_background_image`
/// found nothing at any of the three levels (no level has a direct
/// `p:bgPr/a:blipFill`) and this engine painted a plain white background
/// instead.
///
/// **The `r:embed` id this indirected path reads is resolved against the
/// *theme part's own* relationships file** (`theme_part_name`, a new
/// parameter this run adds), never the winning level's own
/// `slide_part_name`/`layout_part_name`/`master_part_name` — the
/// `a:blipFill` lives inside the theme part's own `a:fmtScheme`, a
/// completely different part than whichever slide/layout/master `p:bg`
/// pointed at it, so its `r:embed` is authored relative to
/// `<theme-part>.xml.rels`, confirmed against the motivating fixture's
/// own `ppt/theme/_rels/theme1.xml.rels`. `theme_tree`/`theme_part_name`
/// are `Option` and gate only this new indirected path — a
/// missing/unresolvable theme still lets the pre-existing direct-`bgPr`
/// path above resolve exactly as before.
///
/// **`a:duotone` recolor, this run**: the returned tuple's own fourth
/// element is the style-matrix-indirected `a:blip/a:duotone` effect
/// (ECMA-376 §20.1.8.23), fully resolved to its two endpoint colors by
/// [`crate::theme::bg_style_slot_blip_duotone`] against the `p:bgRef`'s
/// own color child as the `phClr` substitution source — which is why this
/// function now takes `clr_map`/`scheme` (the same two total-with-defaults
/// values the caller already computed for the solid-color background
/// chain; a duotone's colors resolve through exactly the same scheme
/// lookup every other color in this deck does). `None` whenever that blip
/// authors no `a:duotone` at all — the overwhelmingly common case, in
/// which the decoded image paints unrecolored exactly as before.
///
/// This closes the gap the previous run disclosed here. The motivating
/// fixture's own `a:blipFill` wraps its `a:blip` in an `<a:duotone>`
/// whose two `phClr` children substitute `p:bgRef`'s `<a:schemeClr
/// val="bg2"/>` (-> `p:clrMap` `bg2="dk2"` -> theme1's `a:dk2`
/// `#1E5155`); real PowerPoint paints that slide's background as a dark
/// navy field with a lighter diagonal-edged highlight, where this engine
/// painted the raw, light/neutral source JPEG — 99.01% of pixels
/// differing on a real PowerPoint 16.0 COM-automation export diff, the
/// single largest remaining whole-slide gap in this corpus. The pixel
/// half is `xenon_raster::image::apply_duotone`.
///
/// Scope, unchanged and still disclosed: only the *style-matrix-
/// indirected* background path reads a duotone. A duotone on a direct
/// `p:bgPr/a:blipFill`, on a shape's own `a:blipFill`, or on a `p:pic`'s
/// blip is still not read, and no other `a:blip` effect child
/// (`a:alphaModFix`, `a:biLevel`, `a:clrChange`, `a:lum`, ...) is read
/// anywhere.
///
/// **`a:stretch/a:fillRect` inset, this run**: the returned triple's own
/// third element ([`RasterBgFillRect`]) is the winning level's own
/// `a:fillRect` destination-rect inset (`crate::theme::
/// bg_blip_fill_fill_rect`/`bg_style_slot_blip_fill_rect`, whichever branch
/// above actually resolved the bytes — same "never mixed across levels"
/// posture `tile` already has), defaulting to [`RasterBgFillRect::ZERO`]
/// (a plain full-canvas stretch, this function's entire pre-existing
/// behavior) whenever that level's own reader itself returns `None` — see
/// `bg_blip_fill_fill_rect`'s own doc comment for why the two readers this
/// run adds return a meaningful `Some(ZERO)` in every real case, so this
/// `unwrap_or` fallback is in practice unreachable except as a defensive
/// default. Unlike `tile`, this is **not** wrapped in a further `Option`:
/// a fill-rect inset always has a well-defined value (ECMA's own default,
/// zero on every side), the same "concrete default, not an optional
/// capability" posture [`ImageCrop::NONE`] already establishes for the
/// sibling `a:srcRect` crop, rather than [`Option<RasterBgTileInfo>`]'s
/// own "genuinely absent unless specifically tiled" shape. Root-caused
/// against `Test_Examples/pptx/lo_sd_n821567.pptx` slide1 (a real
/// PowerPoint 16.0 COM-automation export diff, 43% whole-slide pixel
/// difference before this fix): its own `p:spTree` is entirely empty, so
/// the slide's whole visible content *is* this `p:bg/p:bgPr/a:blipFill`
/// with `<a:stretch><a:fillRect t="10000" b="10000"/></a:stretch>` —
/// real PowerPoint insets the image 10% from the top and bottom (leaving
/// the slide's own solid background color, plain white on this fixture,
/// showing through both margins), where this engine previously ignored
/// `a:fillRect` entirely and stretched the image edge-to-edge over the
/// whole canvas.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn resolve_slide_background_image(
    slide_tree: &RawTree,
    slide_part_name: &str,
    layout_tree: Option<&RawTree>,
    layout_part_name: Option<&str>,
    master_tree: Option<&RawTree>,
    master_part_name: Option<&str>,
    theme_tree: Option<&RawTree>,
    theme_part_name: Option<&str>,
    package: &Package,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<(
    Vec<u8>,
    Option<RasterBgTileInfo>,
    RasterBgFillRect,
    Option<RasterDuotone>,
)> {
    let levels: [(Option<&RawTree>, Option<&str>); 3] = [
        (Some(slide_tree), Some(slide_part_name)),
        (layout_tree, layout_part_name),
        (master_tree, master_part_name),
    ];
    for (tree, part_name) in levels {
        // A missing tree/part name at *this* level (e.g. no layout found
        // at all) must fall through to the next level, not abort the
        // whole chain — unlike the `bg_blip_fill`/`resolve_embed_bytes`
        // `?`s below, which are scoped to a `(|| ...)()` closure so their
        // own `None` only skips this one level too.
        let resolved = (|| {
            let t = tree?;
            if let Some(rid) = bg_blip_fill(t) {
                let bytes = resolve_embed_bytes(package, part_name?, &rid)?;
                // Same tree/level `bytes` itself just resolved from — a
                // level's own tile info/fill-rect inset is only ever
                // meaningful paired with that same level's own image,
                // never mixed across levels.
                let tile = bg_blip_fill_tile(t).map(to_bg_tile_info);
                let fill_rect = bg_blip_fill_fill_rect(t)
                    .map(to_bg_fill_rect)
                    .unwrap_or(RasterBgFillRect::ZERO);
                // A *direct* `p:bgPr/a:blipFill` has no `p:bgRef` and so
                // no `phClr` substitution source at all -- a duotone here
                // would need its own literal-color-only contract, a
                // disclosed gap (this function's own doc comment), never
                // a silently mis-substituted color.
                return Some((bytes, tile, fill_rect, None));
            }
            // `bg_blip_fill` found nothing at this level — either this
            // level's own `p:bg` is absent, or (`EG_BackgroundProperties`
            // being a choice) it is a `p:bgRef` rather than a `p:bgPr`.
            // Try the style-matrix indirection to a `blipFill` entry
            // next, still scoped to this same level, before falling
            // through to the next one.
            let theme_t = theme_tree?;
            let theme_name = theme_part_name?;
            let style_ref = bg_style_ref(t)?;
            let rid = bg_style_slot_blip_embed(theme_t, style_ref.idx)?;
            let bytes = resolve_embed_bytes(package, theme_name, &rid)?;
            let tile = bg_style_slot_blip_tile(theme_t, style_ref.idx).map(to_bg_tile_info);
            let fill_rect = bg_style_slot_blip_fill_rect(theme_t, style_ref.idx)
                .map(to_bg_fill_rect)
                .unwrap_or(RasterBgFillRect::ZERO);
            // ECMA-376 §20.1.8.23 `a:blip/a:duotone`, resolved against
            // this same `p:bgRef`'s own color child (`style_ref.fill`) as
            // the `phClr` substitution source -- the same winning level's
            // own style-matrix entry `bytes` itself just resolved from,
            // never mixed across levels, exactly the posture `tile` and
            // `fill_rect` already have. `None` (no `a:duotone` authored)
            // paints the decoded image unrecolored, as before.
            let duotone = bg_style_slot_blip_duotone(
                theme_t,
                style_ref.idx,
                &style_ref.fill,
                clr_map,
                scheme,
            )
            .map(to_duotone);
            Some((bytes, tile, fill_rect, duotone))
        })();
        if resolved.is_some() {
            return resolved;
        }
    }
    None
}

/// `a:stretch/a:fillRect` (a **destination**-rect inset, four Pct1000
/// values `[l, t, r, b]` measured inward from the shape's own fill area)
/// re-expressed as the equivalent **source**-rect crop, so it can ride
/// the [`ImageCrop`] path the raster backend already implements instead
/// of needing a second, parallel destination-side transform.
///
/// **Why the two are equivalent.** `a:stretch` maps the whole source
/// image linearly onto the destination rect `D`, and the shape then clips
/// to its own fill area `S`. What is actually visible is therefore the
/// part of the image covering `S`. With `l`/`r` as fractions of `S`'s own
/// width, `D.x0 = S.x0 + l*S.w` and `D.w = S.w * (1 - l - r)`, so the
/// visible source fraction cut off on the left is
/// `(S.x0 - D.x0) / D.w = -l / (1 - l - r)` -- exactly an `a:srcRect`
/// left inset. Same for the other three sides. A negative `fillRect`
/// inset (the image overflowing the shape) therefore becomes a *positive*
/// crop, and a positive one becomes a negative crop, which
/// [`ImageCrop`]'s own negative-inset handling (`image_decal_subquad`)
/// already paints as a letterboxed image rather than a stretched one.
///
/// Worked on the motivating fixture, `Test_Examples/pptx/
/// lo_sd_tdf134210.pptx`: `t = b = -26000` gives
/// `-(-0.26) / (1 + 0.26 + 0.26) = 0.171`, i.e. a `17105`-Pct1000 top and
/// bottom crop of the 156x238 source -- the head-and-shoulders framing
/// PowerPoint paints, against the whole squashed portrait Xenon painted
/// while this was unread.
///
/// `None` for the identity (`[0, 0, 0, 0]` -- a bare `<a:fillRect/>`,
/// which means "exactly the fill area" and needs no crop at all) and for
/// a degenerate authored rect whose own denominator `1 - l - r` or
/// `1 - t - b` is zero or negative (a `>=100%` combined inset collapses
/// the destination to nothing; REL-REQ-5 -- resolve nothing rather than
/// divide by zero or fabricate a rect).
pub(crate) fn fill_rect_as_crop(fill_rect: [i32; 4]) -> Option<ImageCrop> {
    let [l, t, r, b] = fill_rect;
    if l == 0 && t == 0 && r == 0 && b == 0 {
        return None;
    }
    // Pct1000 throughout; `round_emu` is this workspace's single rounding
    // site (App K B.2), used here exactly as every other Pct1000 scale in
    // this crate uses it.
    let span = |near: i32, far: i32| -> Option<(i32, i32)> {
        let denom = 100_000i128 - i128::from(near) - i128::from(far);
        if denom <= 0 {
            return None;
        }
        let one = i32::try_from(round_emu(-i128::from(near) * 100_000, denom)).ok()?;
        let two = i32::try_from(round_emu(-i128::from(far) * 100_000, denom)).ok()?;
        Some((one, two))
    };
    let (l_pct1000, r_pct1000) = span(l, r)?;
    let (t_pct1000, b_pct1000) = span(t, b)?;
    Some(ImageCrop {
        l_pct1000,
        t_pct1000,
        r_pct1000,
        b_pct1000,
        grayscale: false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::tree::{ChildRef, GroupShape, SpPr, SrcRect};
    use xenon_xml::emit::UnknownBag;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn picture_node(id_key: &str, image_rel: Option<&str>) -> ShapeNode {
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            image_rel: image_rel.map(str::to_string),
            image_link: None,
            // No `a:srcRect` authored in this test helper's own synthetic
            // fixtures -- `SrcRect::default()` is the same "absent = 0,
            // no crop" value `xenon_model::tree::SrcRect`'s own doc
            // comment states as ECMA's default.
            src_rect: SrcRect::default(),
            grayscale: false,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// The identity (`<a:fillRect/>` with no attributes, or none at all)
    /// resolves `None` -- there is nothing to crop, and returning a
    /// zero-crop would make every stretched image pay the crop path.
    #[test]
    fn fill_rect_as_crop_none_for_the_identity() {
        assert_eq!(fill_rect_as_crop([0, 0, 0, 0]), None);
    }

    /// The motivating fixture's own rect, worked by hand:
    /// `t = b = -26000` (Pct1000) means the destination is
    /// `1 + 0.26 + 0.26 = 1.52` shape-heights tall, so the shape sees the
    /// middle `1/1.52` of the image and crops `0.26/1.52 = 0.171052...`
    /// off each of top and bottom -- `17105` in Pct1000, rounded to
    /// nearest by `round_emu`. The horizontal pair authors nothing and
    /// must stay exactly zero, not pick up the vertical value.
    #[test]
    fn fill_rect_as_crop_converts_the_real_fixtures_negative_vertical_inset() {
        assert_eq!(
            fill_rect_as_crop([0, -26_000, 0, -26_000]),
            Some(ImageCrop {
                l_pct1000: 0,
                t_pct1000: 17_105,
                r_pct1000: 0,
                b_pct1000: 17_105,
                grayscale: false,
            })
        );
    }

    /// A POSITIVE inset is the mirror case -- the image is painted
    /// *smaller* than the fill area, which is a NEGATIVE crop
    /// (`ImageCrop`'s own letterboxing path), never a clamp to zero.
    #[test]
    fn fill_rect_as_crop_turns_a_positive_inset_into_a_negative_crop() {
        // l = 25000 (25%) -> -0.25 / (1 - 0.25) = -0.3333 -> -33333.
        let crop = fill_rect_as_crop([25_000, 0, 0, 0]).expect("non-identity");
        assert_eq!(crop.l_pct1000, -33_333);
        assert_eq!(crop.r_pct1000, 0);
        assert_eq!((crop.t_pct1000, crop.b_pct1000), (0, 0));
    }

    /// A degenerate rect whose own insets sum to >= 100% collapses the
    /// destination, so there is no finite source rect to map -- resolve
    /// nothing rather than divide by zero (REL-REQ-5).
    #[test]
    fn fill_rect_as_crop_none_for_a_degenerate_hundred_percent_inset() {
        assert_eq!(fill_rect_as_crop([50_000, 0, 50_000, 0]), None);
        assert_eq!(fill_rect_as_crop([60_000, 0, 60_000, 0]), None);
    }

    /// Deterministic stored-only single-disk ZIP -- copied verbatim from
    /// `xenon-model/tests/package_read.rs`'s own `build_zip` (the
    /// established, already-proven pattern every OPC-building test in
    /// this workspace uses; there is no shared `tests/common` module to
    /// import it from, since integration test files are separate
    /// crates -- Rust's own limitation, not a decision to duplicate).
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

    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    /// A real, minimal, in-memory `.pptx`-shaped OPC package (the exact
    /// three parts `package_read.rs`'s own `tiny_pkg` documents as "the
    /// smallest package the fatal gates accept", plus a slide part, the
    /// slide's own rels part linking `rId1` to a media part, and the
    /// media part itself) — opened through the real
    /// `xenon_opc`/`xenon_model` machinery this crate's own `render.rs`
    /// already opens real decks with, not a hand-rolled in-memory
    /// `ShapeTree`-only fixture (this module's own job is resolving
    /// *real rel-graph edges*, which needs a real openable package to
    /// exercise honestly).
    fn package_with_one_image(media_bytes: &[u8]) -> (Package, &'static str) {
        let slide_rels: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;
        let members: Vec<(&str, &[u8])> = vec![
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", b"<x/>"),
            ("ppt/slides/slide1.xml", b"<x/>"),
            ("ppt/slides/_rels/slide1.xml.rels", slide_rels),
            ("ppt/media/image1.png", media_bytes),
        ];
        let bytes = build_zip(&members);
        let package = Package::open(
            &bytes,
            &xenon_opc::container::OpcLimits::default(),
            &xenon_xml::guard::XmlLimits::default(),
        )
        .expect("a minimal, well-formed package must open");
        (package, "/ppt/slides/slide1.xml")
    }

    #[test]
    fn resolve_slide_images_finds_the_rel_linked_media_parts_raw_bytes() {
        let media_bytes = b"not really a png, just raw bytes to round-trip".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", Some("rId1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(
            images[0].1, media_bytes,
            "the resolved bytes must be the media part's own raw content, \
             byte-for-byte, not re-encoded or otherwise altered"
        );
    }

    /// A `p:graphicFrame` whose `a:graphic` sits in the frame's own
    /// `UnknownBag` exactly as `xenon_model::lift` leaves it, carrying the
    /// real `mc:AlternateContent` shape every OLE-embedded picture in a
    /// real deck has: an `mc:Choice Requires="v"` holding the `p:oleObj`,
    /// and an `mc:Fallback` holding the plain `p:pic` a consumer that
    /// cannot activate the object must render instead. Modeled directly on
    /// `Test_Examples/pptx/poi_alterman_security.pptx` slideLayout1's own
    /// two frames.
    fn ole_graphic_frame_node(id_key: &str, uri: &str, fallback_embed: Option<&str>) -> ShapeNode {
        let mut unknown = UnknownBag::new();
        let fallback = fallback_embed.map_or_else(String::new, |rid| {
            format!(
                r#"<mc:Fallback><p:oleObj name="Image" r:id="rId3"><p:embed/><p:pic><p:nvPicPr/><p:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill></p:pic></p:oleObj></mc:Fallback>"#
            )
        });
        unknown.push(
            xenon_xml::emit::Anchor::AtStart,
            format!(
                r#"<a:graphic><a:graphicData uri="{uri}"><mc:AlternateContent><mc:Choice Requires="v"><p:oleObj spid="_x0000_s1" r:id="rId3"><p:embed/></p:oleObj></mc:Choice>{fallback}</mc:AlternateContent></a:graphicData></a:graphic>"#
            )
            .into_bytes(),
        );
        ShapeNode::GraphicFrame(xenon_model::tree::GraphicFrame {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            xfrm: None,
            graphic_ref: Some(xenon_model::tree::GraphicRef { uri: uri.to_string() }),
            // This helper builds the `mc:AlternateContent` shape whose
            // `p:oleObj` lives inside an `mc:Choice`, which is exactly
            // the shape `GraphicFrame::ole_spid` mining does NOT reach
            // (it only looks for a direct `a:graphicData/p:oleObj`
            // child) -- see `crate::ole_fallback`'s own module doc
            // comment. `None` here is that fact, not an omission.
            ole_spid: None,
            unknown_attrs: vec![],
            unknown,
            at: at(),
        })
    }

    /// ECMA-376 Part 3's MCE fallback rule, pixel-verified against
    /// `Test_Examples/pptx/poi_alterman_security.pptx` slide1: before
    /// this, both of that deck's layout-level OLE frames painted
    /// SPEC-17's hatch placeholder over the two pictures real PowerPoint
    /// actually renders (31.60% whole-slide diff vs a real PowerPoint
    /// 16.0 COM export; 9.92% after).
    #[test]
    fn resolve_slide_images_reads_an_ole_graphic_frames_mc_fallback_picture() {
        let media_bytes = b"pretend png bytes".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let tree = ShapeTree {
            shapes: vec![ole_graphic_frame_node(
                "gf#1",
                crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI,
                Some("rId1"),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1, "the fallback picture must resolve: {images:?}");
        assert_eq!(images[0].0, ObjectId::from_key("gf#1"));
        assert_eq!(images[0].1, media_bytes);
    }

    /// The two "keep the placeholder" cases, so this reader can never
    /// silently reclassify a graphic kind it has no business rendering.
    #[test]
    fn resolve_slide_images_skips_a_graphic_frame_with_no_fallback_and_one_of_another_graphic_kind() {
        let media_bytes = b"pretend png bytes".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let no_fallback = ShapeTree {
            shapes: vec![ole_graphic_frame_node(
                "gf#1",
                crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI,
                None,
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(
            resolve_slide_images(&no_fallback, &package, part_name).is_empty(),
            "an OLE frame whose alternate content has no mc:Fallback picture must              keep SPEC-17's placeholder, not resolve some other blip"
        );
        let chart = ShapeTree {
            shapes: vec![ole_graphic_frame_node(
                "gf#2",
                "http://schemas.openxmlformats.org/drawingml/2006/chart",
                Some("rId1"),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(
            resolve_slide_images(&chart, &package, part_name).is_empty(),
            "only the OLE graphic-data uri is in this reader's scope -- a chart/diagram              frame must keep its existing (unpainted) behavior"
        );
    }

    fn shape_node_with_blip_fill(id_key: &str, r_embed: Option<&str>) -> ShapeNode {
        let mut unknown = UnknownBag::new();
        if let Some(rid) = r_embed {
            unknown.push(
                xenon_xml::emit::Anchor::AtStart,
                format!(r#"<a:blipFill><a:blip r:embed="{rid}"/></a:blipFill>"#).into_bytes(),
            );
        }
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown,
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// The real-file-motivated fix this round adds: a plain `p:sp` (not
    /// a `p:pic`) with a direct `a:blipFill` -- the "photo cropped to a
    /// shape" pattern (e.g. `prstGeom="ellipse"` + `a:blipFill`, a
    /// circular avatar) -- must resolve its own image bytes exactly like
    /// a picture does, not be silently skipped. Real-file confirmation:
    /// `Test_Examples/pptx/lo_sd_tdf134210.pptx` slide1 renders a blank
    /// circle without this (0% ink-overlap against a real PowerPoint PNG
    /// export of the same file); with it, the same real photo paints.
    #[test]
    fn resolve_slide_images_finds_a_shapes_own_direct_blip_fill_not_just_a_pictures() {
        let media_bytes = b"not really a png, just raw bytes to round-trip".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let tree = ShapeTree {
            shapes: vec![shape_node_with_blip_fill("a#1", Some("rId1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(
            images[0].1, media_bytes,
            "a shape's own direct blipFill must resolve the identical \
             byte-for-byte media bytes a p:pic would"
        );
    }

    #[test]
    fn resolve_slide_images_skips_a_shape_with_no_blip_fill_at_all() {
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![shape_node_with_blip_fill("a#1", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(
            resolve_slide_images(&tree, &package, part_name).is_empty(),
            "a plain shape with no a:blipFill at all must contribute no \
             image entry, not fabricate one"
        );
    }

    #[test]
    fn resolve_slide_images_skips_a_picture_with_no_image_rel() {
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(resolve_slide_images(&tree, &package, part_name).is_empty());
    }

    #[test]
    fn resolve_slide_images_skips_a_dangling_rel_id() {
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", Some("rIdDoesNotExist"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(
            resolve_slide_images(&tree, &package, part_name).is_empty(),
            "a rel id with no matching edge must be skipped, not panic or \
             fabricate bytes"
        );
    }

    #[test]
    fn resolve_slide_images_descends_into_groups() {
        let media_bytes = b"grouped picture bytes".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![picture_node("a#1", Some("rId1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(images[0].1, media_bytes);
    }

    // ---------------------------------------------- OLE legacy-VML preview

    fn graphic_frame_node_with_ole_spid(id_key: &str, ole_spid: Option<&str>) -> ShapeNode {
        ShapeNode::GraphicFrame(xenon_model::tree::GraphicFrame {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            xfrm: None,
            graphic_ref: Some(xenon_model::tree::GraphicRef {
                uri: crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI.to_string(),
            }),
            ole_spid: ole_spid.map(str::to_string),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// A real, minimal, in-memory `.pptx`-shaped OPC package carrying the
    /// full `vmlDrawing` chain [`resolve_slide_ole_preview_images`]'s own
    /// doc comment describes: the slide's own `vmlDrawing` relationship
    /// -> `ppt/drawings/vmlDrawing1.vml`'s own `<v:shape id="…">/
    /// <v:imagedata o:relid="rId1">` -> that VML part's OWN separate
    /// rels file -> `ppt/media/image1.png`. `shape_id` is the exact
    /// string the VML part's own `<v:shape id="…">` authors — a caller's
    /// `GraphicFrame::ole_spid` need not match it, letting
    /// [`resolve_slide_ole_preview_images_is_empty_when_the_spid_matches_no_vshape`]
    /// reuse this same package with a deliberately different one.
    fn package_with_one_ole_preview(shape_id: &str, preview_bytes: &[u8]) -> (Package, &'static str) {
        let slide_rels = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
             \x20 <Relationship Id=\"rId1\" Type=\"{VML_DRAWING_RELATIONSHIP_TYPE}\" \
             Target=\"../drawings/vmlDrawing1.vml\"/>\n\
             </Relationships>"
        );
        let vml_drawing = format!(
            "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" \
             xmlns:o=\"urn:schemas-microsoft-com:office:office\">\n\
             \x20<v:shape id=\"{shape_id}\"><v:imagedata o:relid=\"rId1\"/></v:shape>\n\
             </xml>"
        );
        let vml_rels: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;
        let members: Vec<(&str, &[u8])> = vec![
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", b"<x/>"),
            ("ppt/slides/slide1.xml", b"<x/>"),
            ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
            ("ppt/drawings/vmlDrawing1.vml", vml_drawing.as_bytes()),
            ("ppt/drawings/_rels/vmlDrawing1.vml.rels", vml_rels),
            ("ppt/media/image1.png", preview_bytes),
        ];
        let bytes = build_zip(&members);
        let package = Package::open(
            &bytes,
            &xenon_opc::container::OpcLimits::default(),
            &xenon_xml::guard::XmlLimits::default(),
        )
        .expect("a minimal, well-formed package must open");
        (package, "/ppt/slides/slide1.xml")
    }

    /// The full-chain success proof: a `GraphicFrame` whose own
    /// `ole_spid` matches the slide's `vmlDrawing` part's own `<v:shape
    /// id="…">`, whose own `<v:imagedata o:relid="…">` resolves through
    /// that VML part's OWN separate rels file to a real media part —
    /// every link real, every id used exactly once for its own purpose
    /// (never the slide's own rels file resolving the image directly).
    #[test]
    fn resolve_slide_ole_preview_images_resolves_the_real_bytes_through_the_full_vmldrawing_chain(
    ) {
        let preview_bytes = b"not really a png, just raw bytes to round-trip".to_vec();
        let (package, part_name) = package_with_one_ole_preview("_x0000_s1", &preview_bytes);
        let tree = ShapeTree {
            shapes: vec![graphic_frame_node_with_ole_spid("a#1", Some("_x0000_s1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let xml_limits = xenon_xml::guard::XmlLimits::default();
        let images = resolve_slide_ole_preview_images(&tree, &package, part_name, &xml_limits);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(
            images[0].1, preview_bytes,
            "the resolved bytes must be the VML-preview media part's own \
             raw content, byte-for-byte, not re-encoded or otherwise altered"
        );
        assert_eq!(
            images[0].2,
            ImageCrop::NONE,
            "a VML legacy preview authors no a:srcRect/grayscale of its \
             own to carry"
        );
    }

    #[test]
    fn resolve_slide_ole_preview_images_is_empty_when_the_slide_has_no_vmldrawing_relationship_at_all(
    ) {
        // The exact package `resolve_slide_images`' own tests already use
        // -- a real, openable package with an image rel, but never a
        // `vmlDrawing`-typed one -- reused here rather than a fresh
        // fixture, since the point is proving the *absence* of that
        // relationship type short-circuits cleanly, not that some other
        // part of the package is malformed.
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![graphic_frame_node_with_ole_spid("a#1", Some("_x0000_s1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let xml_limits = xenon_xml::guard::XmlLimits::default();
        assert!(
            resolve_slide_ole_preview_images(&tree, &package, part_name, &xml_limits).is_empty(),
            "a slide with no vmlDrawing relationship at all must contribute \
             no OLE-preview entry, never panic or fabricate bytes"
        );
    }

    #[test]
    fn resolve_slide_ole_preview_images_is_empty_when_the_spid_matches_no_vshape() {
        let (package, part_name) =
            package_with_one_ole_preview("_x0000_s1", b"unused preview bytes");
        let tree = ShapeTree {
            // The VML part's own <v:shape> authors id "_x0000_s1"; this
            // frame's own ole_spid deliberately names a different value.
            shapes: vec![graphic_frame_node_with_ole_spid("a#1", Some("_x0000_s999"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let xml_limits = xenon_xml::guard::XmlLimits::default();
        assert!(
            resolve_slide_ole_preview_images(&tree, &package, part_name, &xml_limits).is_empty(),
            "an ole_spid with no matching <v:shape id> in the resolved \
             vmlDrawing part must contribute no entry"
        );
    }

    #[test]
    fn resolve_slide_ole_preview_images_skips_a_graphic_frame_with_no_ole_spid() {
        // A chart-classified (or any non-OLE) GraphicFrame: ole_spid is
        // always None for these (mine_ole_spid only ever finds a real
        // p:oleObj inside an OLE-classified a:graphicData) -- proven here
        // at this layer too, not just by construction at the lift layer,
        // so a future change to this function cannot silently start
        // resolving previews for frames that were never OLE at all.
        let (package, part_name) = package_with_one_ole_preview("_x0000_s1", b"unused");
        let tree = ShapeTree {
            shapes: vec![graphic_frame_node_with_ole_spid("a#1", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let xml_limits = xenon_xml::guard::XmlLimits::default();
        assert!(
            resolve_slide_ole_preview_images(&tree, &package, part_name, &xml_limits).is_empty()
        );
    }

    #[test]
    fn resolve_slide_ole_preview_images_descends_into_groups() {
        let preview_bytes = b"grouped ole preview bytes".to_vec();
        let (package, part_name) = package_with_one_ole_preview("_x0000_s1", &preview_bytes);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![graphic_frame_node_with_ole_spid("a#1", Some("_x0000_s1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let xml_limits = xenon_xml::guard::XmlLimits::default();
        let images = resolve_slide_ole_preview_images(&tree, &package, part_name, &xml_limits);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(images[0].1, preview_bytes);
    }
}
