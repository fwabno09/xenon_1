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

use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{Picture, Shape, ShapeNode, ShapeTree, SrcRect};
use xenon_raster::backend::{BgTileInfo as RasterBgTileInfo, ImageCrop};
use xenon_xml::rawtree::RawTree;

use xenon_layout::color::apply_color_transforms;
use xenon_layout::math::round_emu;
use xenon_raster::backend::Rgba8;

use crate::theme::{
    bg_blip_fill, bg_blip_fill_tile, bg_style_ref, bg_style_slot_blip_duotone,
    bg_style_slot_blip_embed, bg_style_slot_blip_tile, resolve_fill_color_ref,
    shape_blip_fill_grayscl, shape_blip_fill_rid, shape_blip_fill_stretch_rect, BgTileInfo, ClrMap,
    ColorScheme, FillRef,
};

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
            ShapeNode::Group(g) => collect_images(&g.children, package, part_name, out),
            ShapeNode::Connector(_) | ShapeNode::GraphicFrame(_) => {}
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
fn resolve_embed_bytes(package: &Package, part_name: &str, rid: &str) -> Option<Vec<u8>> {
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
/// **`a:duotone` is applied** (third tuple element): when the winning
/// style-matrix `blipFill` entry's own `a:blip` wraps a `<a:duotone>`,
/// its two color children ([`crate::theme::bg_style_slot_blip_duotone`])
/// are resolved here — each one's `phClr`, when that is its base,
/// substituted by the `p:bgRef`'s own color with the `bgRef`'s own
/// transform chain applied first and the duotone child's own second,
/// exactly the composition [`crate::theme::resolve_bg_full`] performs for
/// the solid-fill slot — and handed to
/// `xenon_raster::image::apply_duotone`, which does the per-pixel recolor.
/// `None` whenever the entry authors no `a:duotone`, when either end
/// fails to resolve, or on the *direct* `p:bgPr/a:blipFill` path (a
/// direct background blip's own `a:duotone` is a separate, still-unread
/// case — no fixture in this corpus authors one).
///
/// Any other blip-effect child (`a:biLevel`, `a:alphaModFix`, …) remains
/// unread and unapplied at every level.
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
) -> Option<(Vec<u8>, Option<RasterBgTileInfo>, Option<(Rgba8, Rgba8)>)> {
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
                // level's own tile info is only ever meaningful paired
                // with that same level's own image, never mixed across
                // levels.
                let tile = bg_blip_fill_tile(t).map(to_bg_tile_info);
                return Some((bytes, tile, None));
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
            let duotone = bg_style_slot_blip_duotone(theme_t, style_ref.idx).and_then(
                |(shadow, highlight)| {
                    Some((
                        resolve_duotone_end(&shadow, &style_ref.fill, clr_map, scheme)?,
                        resolve_duotone_end(&highlight, &style_ref.fill, clr_map, scheme)?,
                    ))
                },
            );
            Some((bytes, tile, duotone))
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
fn fill_rect_as_crop(fill_rect: [i32; 4]) -> Option<ImageCrop> {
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

/// One end of an `a:duotone` pair -> a concrete [`Rgba8`].
///
/// A theme's duotone children are always `<a:schemeClr val="phClr">` in
/// practice, so the ordinary path is the `phClr` substitution: the base
/// color comes from the `p:bgRef`'s own color reference (`bg_ref`), and
/// the transform chain is the `bgRef`'s own ops followed by this
/// child's — the same order, and the same
/// [`apply_color_transforms`] driver, [`crate::theme::resolve_bg_full`]
/// uses for the solid-fill slot. A child that names a real color of its
/// own instead (legal per `EG_ColorChoice`, unseen in this corpus)
/// resolves directly through its own base and ops, with the `bgRef`
/// contributing nothing — a `phClr` placeholder is the *only* thing the
/// `bgRef` is there to fill in.
///
/// Alpha is dropped: [`Rgba8`] here feeds a per-pixel image recolor whose
/// own alpha comes from the image, not from the duotone endpoints (no
/// theme in this corpus authors an `a:alpha` on a duotone child).
fn resolve_duotone_end(
    end: &FillRef,
    bg_ref: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgba8> {
    let is_ph_clr = matches!(&end.base, crate::theme::FillColorRef::Scheme(s) if s == "phClr");
    let (base, ops) = if is_ph_clr {
        let mut ops = bg_ref.transforms.clone();
        ops.extend(end.transforms.iter().copied());
        (&bg_ref.base, ops)
    } else {
        (&end.base, end.transforms.clone())
    };
    let rgb = resolve_fill_color_ref(base, clr_map, scheme)?;
    let out = apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops);
    Some(Rgba8 {
        r: out.r,
        g: out.g,
        b: out.b,
        a: 255,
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
}
