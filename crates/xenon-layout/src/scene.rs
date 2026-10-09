//! SPEC-04 resolved-scene output (LR-REQ-13/14/15; LR-A6/A7; LR-INV-1/4):
//! flattens the P0 shape tree (`p:sp`/`p:pic`/`p:grpSp`/`p:cxnSp`/
//! `p:graphicFrame`, any nesting depth) into a flat, z-ordered
//! `Vec<ResolvedShape>` — a `ShapeNode::Connector` resolves its geometry
//! exactly like a `ShapeNode::Shape` (same match arm, both bind the
//! identical `Shape` struct — see that variant's own doc comment);
//! `ShapeNode::GraphicFrame` gets its own arm (its `xfrm` is a direct
//! field, not `p:spPr`-nested) but the same xfrm-then-placeholder-chain
//! resolution shape. Group nesting does not survive into the resolved
//! scene (LR-A7's reference pseudocode:
//! `flatten_z(slide.shapes)`), each shape carrying the single composed
//! [`crate::affine::Affine2Fx`] that maps its own authored `(off, ext)`
//! frame to absolute slide-EMU space, including every ancestor group's
//! child-remap *and* rotation/flip (App K B.6's full nested composition —
//! not just the scale/translate half).
//!
//! Pure function of its input (LR-INV-1/4): no model mutation, no ambient
//! state, no floats. [`resolve_scene`] treats a shape (or group) with
//! `xfrm: None` as having no resolved geometry (SPEC-01 §18's inherit/
//! degenerate rule): it is *skipped*, not placed at a fabricated origin,
//! and a [`LayoutNote::MissingTransform`] records the fact for callers
//! that want it (the "diagnosed or skipped, your call" instruction — this
//! module does both). A group with no transform drops its entire subtree
//! (there is no frame to place its children in).
//! [`resolve_scene_with_chain`] is the placeholder-aware sibling: a `p:sp`
//! with a `p:ph` link and no own `a:xfrm` inherits one from a matching
//! placeholder in the caller-supplied layout/master `ShapeTree`s instead
//! of being skipped (position/size only — see its own doc comment for
//! what is still out of scope).
//!
//! **Recorded limitation:** [`ResolvedShape::device_aabb`] returns the
//! axis-aligned bounding box of the shape's four transformed corners. When
//! no ancestor group is rotated this *is* the shape's true resolved
//! rectangle; when an ancestor group carries its own rotation, the shape's
//! true device footprint is a rotated quadrilateral and the AABB
//! over-covers it. `xenon-raster`'s current slice draws only axis-aligned
//! rectangle outlines (no rotated-path support yet), so it consumes the
//! AABB — an honest, explicitly-scoped simplification for this iteration,
//! not a claim of pixel-exact rotated geometry.

use crate::affine::{
    child_remap_transform, normalize_rot_60k, shape_local_transform, Affine2Fx, FX_ONE,
};
use sha2::{Digest, Sha256};
// Re-exported (not just `use`d): xenon-raster consumes `ResolvedShape` by
// value and needs to name `ObjectId` (e.g. for `src` field access /
// diagnostics correlation, RN-REQ-3) without its own direct dependency on
// xenon-model, which the ARCH-REQ-1 edge set (layer_check.rs) does not
// permit for xenon-raster (xenon-raster -> xenon-layout only).
pub use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree, SpPr, Xfrm};

/// One shape's fully resolved geometry: identity, the composed transform
/// from its own local frame to slide-absolute EMU space, its own local
/// `(off, ext)` box (the input [`Affine2Fx::apply_point`] expects), and
/// its own (not ancestor-composed) rotation/flip for callers that want the
/// per-shape provenance separately from the folded-in transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedShape {
    /// The shape's derived identity (SPEC-01 §5 / B.4).
    pub id: ObjectId,
    /// Local-frame-to-slide-EMU-space transform (B.6; includes every
    /// ancestor group's child-remap and rotation/flip, and this shape's
    /// own rotation/flip).
    pub transform: Affine2Fx,
    /// The shape's own authored offset, in the frame `transform` expects
    /// as input.
    pub local_off: (i64, i64),
    /// The shape's own authored extent.
    pub local_ext: (i64, i64),
    /// This shape's own normalized rotation (1/60000 degree, `[0,
    /// 21_600_000)`) — *not* summed with ancestor group rotation (already
    /// folded into `transform`); provenance only.
    pub rot_60kdeg: i64,
    /// This shape's own `flipH`.
    pub flip_h: bool,
    /// This shape's own `flipV`.
    pub flip_v: bool,
}

impl ResolvedShape {
    /// The shape's four local-box corners mapped through `transform` into
    /// slide-EMU space, in a fixed order (top-left, top-right,
    /// bottom-left, bottom-right of the *local* box — not necessarily
    /// that order any more once rotation makes them a quadrilateral).
    #[must_use]
    pub fn device_corners(&self) -> [(i64, i64); 4] {
        let (ox, oy) = self.local_off;
        let (cx, cy) = self.local_ext;
        [
            self.transform.apply_point(ox, oy),
            self.transform.apply_point(ox + cx, oy),
            self.transform.apply_point(ox, oy + cy),
            self.transform.apply_point(ox + cx, oy + cy),
        ]
    }

    /// Axis-aligned bounding box `(min_x, min_y, max_x, max_y)` of
    /// [`Self::device_corners`] — see the module docs' recorded limitation
    /// for when this is exact vs. an over-cover.
    #[must_use]
    pub fn device_aabb(&self) -> (i64, i64, i64, i64) {
        let corners = self.device_corners();
        let mut min_x = corners[0].0;
        let mut max_x = corners[0].0;
        let mut min_y = corners[0].1;
        let mut max_y = corners[0].1;
        for &(x, y) in &corners[1..] {
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
        }
        (min_x, min_y, max_x, max_y)
    }
}

/// Facts recorded during resolution (SPEC-04 "M3 only records facts" —
/// scoring/diagnostics proper belongs to SPEC-06/xenon-verify; this is the
/// narrow geometry-resolution subset of that recording duty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutNote {
    /// A shape or group had no `a:xfrm` (or no `p:spPr`/`p:grpSpPr` at
    /// all) and was skipped rather than placed at a fabricated origin.
    MissingTransform {
        /// The skipped node's identity.
        object_id: ObjectId,
    },
    /// A group's `chExt` was zero/negative on the named axis; that axis'
    /// scale clamped to zero (LR-A6 degenerate rule; see the flag recorded
    /// in `crate::affine`'s `DegenerateAxes` doc comment for the B.6-vs-
    /// SPEC-04 contradiction this follows).
    DegenerateChildExtent {
        /// The group's identity.
        group_id: ObjectId,
        /// True iff the X axis degenerated.
        x: bool,
        /// True iff the Y axis degenerated.
        y: bool,
    },
}

/// The resolved output of one slide-bearing part: slide dimensions (passed
/// in by the caller — `xenon-model` does not yet model
/// `p:presentation/p:sldSz`, so this crate stays a pure function of
/// whatever the caller supplies, LR-INV-1) plus every placeable shape,
/// flattened and z-ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedScene {
    /// Slide width, EMU.
    pub slide_w_emu: i64,
    /// Slide height, EMU.
    pub slide_h_emu: i64,
    /// Every resolved shape, in z-order (document order after flattening —
    /// RN-REQ-17: a group's children paint contiguously at the position
    /// the group would have occupied, which this DFS produces naturally).
    pub shapes: Vec<ResolvedShape>,
    /// Facts recorded while resolving (see [`LayoutNote`]).
    pub notes: Vec<LayoutNote>,
    /// `(shape id, (sx, sy))` in Q16.16 for every shape whose ancestor
    /// groups compose a child-space remap other than 1:1 on at least one
    /// axis — the **pure scale** half of [`ResolvedShape::transform`],
    /// with every rotation and flip in the chain left out.
    ///
    /// [`ResolvedShape::local_ext`] is deliberately the shape's own
    /// *authored* extent, in the frame `transform` consumes as its
    /// input; for a shape under a group that declares `chExt != ext`
    /// that frame is not slide space, so `local_ext` is not a size in
    /// EMU-on-the-slide at all. Anything that needs the box the shape
    /// actually occupies — text wrapping, paragraph alignment, vertical
    /// anchoring — must ask [`ResolvedScene::device_ext`] instead, which
    /// is what this table exists to answer.
    ///
    /// **Entries exist only where the answer differs from `local_ext`.**
    /// A shape with no ancestor group, or one whose groups all declare a
    /// 1:1 child space, is absent, and `device_ext` then returns
    /// `local_ext` verbatim — so no un-scaled shape anywhere can change
    /// behavior because this table exists.
    ///
    /// Rotation and flips are excluded on purpose rather than as a
    /// simplification: an ancestor group's rotation turns the shape's
    /// device footprint into a rotated quadrilateral, but the text
    /// inside rotates *with* it, so the box the text is laid out in
    /// keeps the dimensions recorded here. Flips negate a direction, not
    /// a size.
    ///
    /// A group whose `chExt` degenerated (LR-A6, [`LayoutNote::
    /// DegenerateChildExtent`]) contributes **no** scale: its children's
    /// geometry is already clamped to zero and a zero-sized text box is
    /// not a more honest answer than the authored one.
    pub child_space_scales: Vec<(ObjectId, (i64, i64))>,
}

/// `(scale_fx * v) / FX_ONE`, rounded once (B.46) — one axis of the
/// child-space scale applied to one authored extent.
fn fx_scale_1d(scale_fx: i64, v: i64) -> i64 {
    crate::math::round_emu(
        i128::from(scale_fx) * i128::from(v),
        i128::from(crate::affine::FX_ONE),
    )
}

impl ResolvedScene {
    /// The extent `id` actually occupies on the slide, in EMU: its own
    /// authored [`ResolvedShape::local_ext`] with every ancestor group's
    /// child-space remap applied ([`Self::child_space_scales`]).
    ///
    /// `None` when `id` is not in [`Self::shapes`] at all — the same
    /// "nothing resolved, degrade rather than fabricate" answer callers
    /// already get from looking the shape up themselves (REL-REQ-5).
    ///
    /// Equal to `local_ext` **exactly**, not approximately, for every
    /// shape outside a scaled group: the lookup misses and the authored
    /// value is returned unchanged, with no arithmetic performed on it.
    #[must_use]
    pub fn device_ext(&self, id: ObjectId) -> Option<(i64, i64)> {
        let (cx, cy) = self.shapes.iter().find(|s| s.id == id)?.local_ext;
        match self
            .child_space_scales
            .iter()
            .find(|(sid, _)| *sid == id)
            .map(|(_, s)| *s)
        {
            Some((sx, sy)) => Some((fx_scale_1d(sx, cx), fx_scale_1d(sy, cy))),
            None => Some((cx, cy)),
        }
    }
}

/// Resolve one part's shape tree (LR-A7's `layout_slide` driver, geometry
/// half only — no text/style/autofit in this slice).
#[must_use]
pub fn resolve_scene(tree: &ShapeTree, slide_w_emu: i64, slide_h_emu: i64) -> ResolvedScene {
    let mut shapes = Vec::new();
    let mut notes = Vec::new();
    let mut child_space_scales = Vec::new();
    walk(
        &tree.shapes,
        &Affine2Fx::IDENTITY,
        NO_CHILD_SCALE,
        &mut shapes,
        &mut notes,
        &mut child_space_scales,
    );
    ResolvedScene {
        slide_w_emu,
        slide_h_emu,
        shapes,
        notes,
        child_space_scales,
    }
}

/// Resolve one slide part's scene the same way as [`resolve_scene`], but
/// with placeholder xfrm **inheritance**: a `p:sp` with a `p:ph` link and
/// no own `a:xfrm` looks up a matching placeholder in `layout`, then
/// `master`, and — if found — inherits that placeholder's whole `a:xfrm`
/// (off/ext/rot/flip together, per ECMA's whole-transform inheritance
/// rule) instead of being skipped. Groups and pictures are unaffected
/// (SPEC-01's P0 tree does not carry a `p:ph` link on `Picture` yet — a
/// recorded gap, not silently covered here).
///
/// **Deliberately narrow, not SPEC-04's full resolution chain**: this
/// inherits *position/size only*. Color, font, and style inheritance
/// (theme/`clrMap`/`txStyles`) are unimplemented — a shape whose
/// placeholder chain resolves a position still renders with no fill/text
/// styling, same as every other shape in this raster slice.
#[must_use]
pub fn resolve_scene_with_chain(
    slide: &ShapeTree,
    layout: Option<&ShapeTree>,
    master: Option<&ShapeTree>,
    slide_w_emu: i64,
    slide_h_emu: i64,
) -> ResolvedScene {
    let mut shapes = Vec::new();
    let mut notes = Vec::new();
    let mut child_space_scales = Vec::new();
    walk_with_chain(
        &slide.shapes,
        &Affine2Fx::IDENTITY,
        NO_CHILD_SCALE,
        layout,
        master,
        &mut shapes,
        &mut notes,
        &mut child_space_scales,
    );
    ResolvedScene {
        slide_w_emu,
        slide_h_emu,
        shapes,
        notes,
        child_space_scales,
    }
}

/// The child-space scale a top-level shape sees: 1:1 on both axes.
/// Composing it with anything is exact (`round_emu(FX_ONE * v, FX_ONE)
/// == v` for every `v`), which is what lets an unscaled group's children
/// stay byte-identical rather than merely close.
const NO_CHILD_SCALE: (i64, i64) = (FX_ONE, FX_ONE);

/// One level of child-space scale composed onto the chain above it.
fn compose_child_scale(outer: (i64, i64), inner: (i64, i64)) -> (i64, i64) {
    (
        fx_scale_1d(outer.0, inner.0),
        fx_scale_1d(outer.1, inner.1),
    )
}

/// Record `id`'s child-space scale, unless it is the 1:1 identity — see
/// [`ResolvedScene::child_space_scales`] for why absence is the point.
fn record_child_scale(id: ObjectId, scale: (i64, i64), out: &mut Vec<(ObjectId, (i64, i64))>) {
    if scale != NO_CHILD_SCALE {
        out.push((id, scale));
    }
}

/// SPEC-10 DET-REQ-3: a canonical SHA-256 digest over `scene`'s resolved
/// geometry — the cross-platform determinism comparand ("Hash rules",
/// DET-REQ-8's fourth artifact class). Two independent resolutions of the
/// same input (same shape tree, same slide dimensions) must produce the
/// identical digest, on any platform, forever — that is the entire point
/// of a fingerprint DET-REQ-2/7 can compare cross-platform without ever
/// shipping raw pixels.
///
/// **Honest scope**: DET-REQ-3's own text names three inputs — "rects,
/// transforms, per-line glyph ids + advances". Only the first two exist as
/// an addressable value at this layer: [`ResolvedScene`] *is* "rects +
/// transforms" (every [`ResolvedShape`]'s `transform`, `local_off`,
/// `local_ext` — the exact fields [`ResolvedShape::device_aabb`] derives
/// its rects from). Per-line glyph ids/advances are computed several
/// layers downstream, inside `xenon-core::render`'s text-shaping pipeline
/// ([`crate::shape::ShapedGlyphEmu`]), and are not threaded back into
/// `ResolvedScene` or any other single hashable value yet — there is no
/// producer to fingerprint, the same gap
/// `crates/xenon-core/tests/determinism.rs`'s own module doc records for
/// DET-REQ-8's IR/report artifact classes. This function covers the
/// geometry half of DET-REQ-3 only; a later slice that folds shaped-glyph
/// output into (or alongside) `ResolvedScene` should *extend* this hash
/// (e.g. append a distinct section after the existing one, never
/// interleave), not replace it, so old fingerprints stay meaningful as a
/// floor rather than silently changing meaning underfoot.
///
/// **Canonical form** (fixed-width little-endian integers throughout, so
/// the byte stream has exactly one valid encoding per input — ARCH-REQ-18's
/// "no floats in resolved geometry" rule already means every field hashed
/// here is an exact integer, so there is no rounding-mode or textual-
/// formatting ambiguity to canonicalize away, only a byte-order choice):
/// `slide_w_emu`, `slide_h_emu` (`i64` each), then the shape count (`u64`
/// — so an empty scene and a hypothetical future zero-byte shape record
/// cannot collide on "no shape bytes at all"), then, **in
/// `scene.shapes` order** (order is deliberately part of the fingerprint:
/// z-order is observable render behavior, RN-REQ-17, so a
/// reordering-without-content-change bug must change the digest too — the
/// project's own "check ORDER/STRUCTURE, not just presence" standing test
/// discipline applied to this hash), each shape's [`ObjectId`] raw 16
/// bytes, its [`Affine2Fx`]'s six fixed-point components (`a, b, c, d, e,
/// f`, in that field order), `local_off`, `local_ext`, `rot_60kdeg`,
/// `flip_h`, `flip_v`.
///
/// **Deliberately excludes `scene.notes`**: a [`LayoutNote`] is
/// diagnostic commentary *about* resolution (a missing transform, a
/// degenerate child extent), not itself "resolved geometry" in DET-REQ-3's
/// sense. DET-REQ-8 already lists "canonical report JSON" as its own,
/// separate hashable artifact class; a future slice that wants notes
/// covered by the determinism gate too should hash them under that class,
/// not fold them silently into the geometry comparand here.
///
/// **And deliberately excludes [`ResolvedScene::child_space_scales`]**,
/// for the opposite reason: it is not *additional* geometry but a
/// decomposition of geometry already hashed. Every scale it records is
/// the pure-scale half of a [`ResolvedShape::transform`] whose six
/// components are hashed above, so folding it in would hash the same
/// fact twice and silently change every fingerprint ever recorded
/// without any resolved geometry having moved. Two resolutions that
/// agree on every shape's `transform`/`local_off`/`local_ext` cannot
/// disagree here — the table is derived from the same group walk, by
/// the same `round_emu` steps.
#[must_use]
pub fn geometry_fingerprint(scene: &ResolvedScene) -> String {
    let mut hasher = Sha256::new();
    hasher.update(scene.slide_w_emu.to_le_bytes());
    hasher.update(scene.slide_h_emu.to_le_bytes());
    hasher.update((scene.shapes.len() as u64).to_le_bytes());
    for shape in &scene.shapes {
        hasher.update(shape.id.as_bytes());
        hasher.update(shape.transform.a.to_le_bytes());
        hasher.update(shape.transform.b.to_le_bytes());
        hasher.update(shape.transform.c.to_le_bytes());
        hasher.update(shape.transform.d.to_le_bytes());
        hasher.update(shape.transform.e.to_le_bytes());
        hasher.update(shape.transform.f.to_le_bytes());
        hasher.update(shape.local_off.0.to_le_bytes());
        hasher.update(shape.local_off.1.to_le_bytes());
        hasher.update(shape.local_ext.0.to_le_bytes());
        hasher.update(shape.local_ext.1.to_le_bytes());
        hasher.update(shape.rot_60kdeg.to_le_bytes());
        hasher.update([u8::from(shape.flip_h), u8::from(shape.flip_v)]);
    }
    format!("{:x}", hasher.finalize())
}

#[allow(clippy::too_many_arguments)]
fn walk_with_chain(
    nodes: &[ShapeNode],
    incoming: &Affine2Fx,
    child_scale: (i64, i64),
    layout: Option<&ShapeTree>,
    master: Option<&ShapeTree>,
    out: &mut Vec<ResolvedShape>,
    notes: &mut Vec<LayoutNote>,
    scales: &mut Vec<(ObjectId, (i64, i64))>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => match sp_pr_xfrm(&s.sp_pr) {
                Some(xfrm) => {
                    resolve_leaf_xfrm(s.id, xfrm, incoming, out);
                    record_child_scale(s.id, child_scale, scales);
                }
                None => match s
                    .ph
                    .as_ref()
                    .and_then(|ph| crate::placeholder::resolve_placeholder_xfrm(ph, layout, master))
                {
                    Some((inherited, _level)) => {
                        resolve_leaf_xfrm(s.id, inherited, incoming, out);
                        record_child_scale(s.id, child_scale, scales);
                    }
                    None => notes.push(LayoutNote::MissingTransform { object_id: s.id }),
                },
            },
            ShapeNode::Picture(p) => match sp_pr_xfrm(&p.sp_pr) {
                Some(xfrm) => {
                    resolve_leaf_xfrm(p.id, xfrm, incoming, out);
                    record_child_scale(p.id, child_scale, scales);
                }
                None => match p
                    .ph
                    .as_ref()
                    .and_then(|ph| crate::placeholder::resolve_placeholder_xfrm(ph, layout, master))
                {
                    Some((inherited, _level)) => {
                        resolve_leaf_xfrm(p.id, inherited, incoming, out);
                        record_child_scale(p.id, child_scale, scales);
                    }
                    None => notes.push(LayoutNote::MissingTransform { object_id: p.id }),
                },
            },
            ShapeNode::GraphicFrame(gf) => match gf.xfrm.as_ref() {
                Some(xfrm) => {
                    resolve_leaf_xfrm(gf.id, xfrm, incoming, out);
                    record_child_scale(gf.id, child_scale, scales);
                }
                None => match gf
                    .ph
                    .as_ref()
                    .and_then(|ph| crate::placeholder::resolve_placeholder_xfrm(ph, layout, master))
                {
                    Some((inherited, _level)) => {
                        resolve_leaf_xfrm(gf.id, inherited, incoming, out);
                        record_child_scale(gf.id, child_scale, scales);
                    }
                    None => notes.push(LayoutNote::MissingTransform { object_id: gf.id }),
                },
            },
            ShapeNode::Group(g) => {
                let Some(xfrm) = sp_pr_xfrm(&g.grp_sp_pr) else {
                    notes.push(LayoutNote::MissingTransform { object_id: g.id });
                    continue;
                };
                let off = xfrm.off_emu();
                let ext = xfrm.ext_emu();
                let own_m = shape_local_transform(
                    off.x,
                    off.y,
                    ext.cx,
                    ext.cy,
                    xfrm.rot_60kdeg,
                    xfrm.flip_h,
                    xfrm.flip_v,
                );
                let group_transform = incoming.compose(&own_m);
                let ch_off = xfrm.ch_off.as_ref().map_or((0, 0), |p| (p.x, p.y));
                let ch_ext = xfrm
                    .ch_ext
                    .as_ref()
                    .map_or((ext.cx, ext.cy), |s| (s.cx, s.cy));
                let (remap, deg) =
                    child_remap_transform((off.x, off.y), (ext.cx, ext.cy), ch_off, ch_ext);
                if deg.any() {
                    notes.push(LayoutNote::DegenerateChildExtent {
                        group_id: g.id,
                        x: deg.x,
                        y: deg.y,
                    });
                }
                let children_incoming = group_transform.compose(&remap);
                // A degenerate `chExt` contributes no scale at all —
                // see `ResolvedScene::child_space_scales`.
                let children_scale = if deg.any() {
                    child_scale
                } else {
                    compose_child_scale(child_scale, (remap.a, remap.d))
                };
                walk_with_chain(
                    &g.children,
                    &children_incoming,
                    children_scale,
                    layout,
                    master,
                    out,
                    notes,
                    scales,
                );
            }
        }
    }
}

/// Shared tail of [`resolve_leaf`]/the chain-aware path: build the local
/// transform for one already-resolved `xfrm` (own or inherited) and push
/// the resolved shape.
fn resolve_leaf_xfrm(
    id: ObjectId,
    xfrm: &Xfrm,
    incoming: &Affine2Fx,
    out: &mut Vec<ResolvedShape>,
) {
    let off = xfrm.off_emu();
    let ext = xfrm.ext_emu();
    let own_m = shape_local_transform(
        off.x,
        off.y,
        ext.cx,
        ext.cy,
        xfrm.rot_60kdeg,
        xfrm.flip_h,
        xfrm.flip_v,
    );
    let transform = incoming.compose(&own_m);
    out.push(ResolvedShape {
        id,
        transform,
        local_off: (off.x, off.y),
        local_ext: (ext.cx, ext.cy),
        rot_60kdeg: normalize_rot_60k(xfrm.rot_60kdeg),
        flip_h: xfrm.flip_h,
        flip_v: xfrm.flip_v,
    });
}

fn walk(
    nodes: &[ShapeNode],
    incoming: &Affine2Fx,
    child_scale: (i64, i64),
    out: &mut Vec<ResolvedShape>,
    notes: &mut Vec<LayoutNote>,
    scales: &mut Vec<(ObjectId, (i64, i64))>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                resolve_leaf(s.id, &s.sp_pr, incoming, child_scale, out, notes, scales)
            }
            ShapeNode::Picture(p) => {
                resolve_leaf(p.id, &p.sp_pr, incoming, child_scale, out, notes, scales)
            }
            ShapeNode::GraphicFrame(gf) => match gf.xfrm.as_ref() {
                Some(xfrm) => {
                    resolve_leaf_xfrm(gf.id, xfrm, incoming, out);
                    record_child_scale(gf.id, child_scale, scales);
                }
                None => notes.push(LayoutNote::MissingTransform { object_id: gf.id }),
            },
            ShapeNode::Group(g) => {
                let Some(xfrm) = sp_pr_xfrm(&g.grp_sp_pr) else {
                    notes.push(LayoutNote::MissingTransform { object_id: g.id });
                    continue;
                };
                let off = xfrm.off_emu();
                let ext = xfrm.ext_emu();
                let own_m = shape_local_transform(
                    off.x,
                    off.y,
                    ext.cx,
                    ext.cy,
                    xfrm.rot_60kdeg,
                    xfrm.flip_h,
                    xfrm.flip_v,
                );
                let group_transform = incoming.compose(&own_m);

                let ch_off = xfrm.ch_off.as_ref().map_or((0, 0), |p| (p.x, p.y));
                let ch_ext = xfrm
                    .ch_ext
                    .as_ref()
                    .map_or((ext.cx, ext.cy), |s| (s.cx, s.cy));
                let (remap, deg) =
                    child_remap_transform((off.x, off.y), (ext.cx, ext.cy), ch_off, ch_ext);
                if deg.any() {
                    notes.push(LayoutNote::DegenerateChildExtent {
                        group_id: g.id,
                        x: deg.x,
                        y: deg.y,
                    });
                }
                let children_incoming = group_transform.compose(&remap);
                // A degenerate `chExt` contributes no scale at all —
                // see `ResolvedScene::child_space_scales`.
                let children_scale = if deg.any() {
                    child_scale
                } else {
                    compose_child_scale(child_scale, (remap.a, remap.d))
                };
                walk(
                    &g.children,
                    &children_incoming,
                    children_scale,
                    out,
                    notes,
                    scales,
                );
            }
        }
    }
}

fn resolve_leaf(
    id: ObjectId,
    sp_pr: &Option<SpPr>,
    incoming: &Affine2Fx,
    child_scale: (i64, i64),
    out: &mut Vec<ResolvedShape>,
    notes: &mut Vec<LayoutNote>,
    scales: &mut Vec<(ObjectId, (i64, i64))>,
) {
    match sp_pr_xfrm(sp_pr) {
        Some(xfrm) => {
            resolve_leaf_xfrm(id, xfrm, incoming, out);
            record_child_scale(id, child_scale, scales);
        }
        None => notes.push(LayoutNote::MissingTransform { object_id: id }),
    }
}

fn sp_pr_xfrm(sp_pr: &Option<SpPr>) -> Option<&xenon_model::tree::Xfrm> {
    sp_pr.as_ref()?.xfrm.as_ref()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::object_id::ObjectId;
    use xenon_model::tree::{
        ChildRef, PhRef, Picture, PointEl, Shape, SizeEl, SrcRect, UnknownBag, Xfrm,
    };

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn xfrm(
        off: Option<(i64, i64)>,
        ext: Option<(i64, i64)>,
        ch_off: Option<(i64, i64)>,
        ch_ext: Option<(i64, i64)>,
        rot: i32,
        flip_h: bool,
        flip_v: bool,
    ) -> Xfrm {
        Xfrm {
            rot_60kdeg: rot,
            flip_h,
            flip_v,
            off: off.map(|(x, y)| PointEl {
                x,
                y,
                unknown_attrs: vec![],
                at: at(),
            }),
            ext: ext.map(|(cx, cy)| SizeEl {
                cx,
                cy,
                unknown_attrs: vec![],
                at: at(),
            }),
            ch_off: ch_off.map(|(x, y)| PointEl {
                x,
                y,
                unknown_attrs: vec![],
                at: at(),
            }),
            ch_ext: ch_ext.map(|(cx, cy)| SizeEl {
                cx,
                cy,
                unknown_attrs: vec![],
                at: at(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn shape(id_key: &str, sp_xfrm: Option<Xfrm>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: sp_xfrm.map(|xfrm| SpPr {
                xfrm: Some(xfrm),
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn shape_with_ph(
        id_key: &str,
        sp_xfrm: Option<Xfrm>,
        ph_type: Option<&str>,
        idx: Option<u32>,
    ) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            sp_pr: sp_xfrm.map(|xfrm| SpPr {
                xfrm: Some(xfrm),
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn picture_with_ph(
        id_key: &str,
        sp_xfrm: Option<Xfrm>,
        ph_type: Option<&str>,
        idx: Option<u32>,
    ) -> ShapeNode {
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            image_rel: None,
            image_link: None,
            // No `a:srcRect` authored in this test helper's own synthetic
            // fixtures -- `SrcRect::default()` is the same "absent = 0,
            // no crop" value `xenon_model::tree::SrcRect`'s own doc
            // comment states as ECMA's default.
            src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
            sp_pr: sp_xfrm.map(|xfrm| SpPr {
                xfrm: Some(xfrm),
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn tree_of(shapes: Vec<ShapeNode>) -> ShapeTree {
        ShapeTree {
            shapes,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn top_level_unrotated_shape_resolves_to_its_own_rect() {
        let tree = ShapeTree {
            shapes: vec![shape(
                "p1#1",
                Some(xfrm(
                    Some((838_200, 365_125)),
                    Some((10_515_600, 1_325_563)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        assert_eq!(scene.shapes.len(), 1);
        assert!(scene.notes.is_empty());
        let aabb = scene.shapes[0].device_aabb();
        assert_eq!(
            aabb,
            (838_200, 365_125, 838_200 + 10_515_600, 365_125 + 1_325_563)
        );
    }

    #[test]
    fn shape_without_xfrm_is_skipped_and_noted() {
        let tree = ShapeTree {
            shapes: vec![shape("p1#2", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        assert!(scene.shapes.is_empty());
        assert_eq!(
            scene.notes,
            vec![LayoutNote::MissingTransform {
                object_id: ObjectId::from_key("p1#2")
            }]
        );
    }

    /// A shape rotated 90 degrees about its own center: its AABB stays the
    /// same size for a non-square box only if width/height swap — pin the
    /// swapped-dimension AABB directly (a 400000x200000 box rotated 90
    /// degrees about its center occupies a 200000x400000 AABB).
    #[test]
    fn rotated_shape_aabb_reflects_the_rotation() {
        let tree = ShapeTree {
            shapes: vec![shape(
                "p1#3",
                Some(xfrm(
                    Some((1_000_000, 1_000_000)),
                    Some((400_000, 200_000)),
                    None,
                    None,
                    5_400_000, // 90 degrees
                    false,
                    false,
                )),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        let (min_x, min_y, max_x, max_y) = scene.shapes[0].device_aabb();
        assert_eq!(max_x - min_x, 200_000);
        assert_eq!(max_y - min_y, 400_000);
    }

    #[test]
    fn placeholder_with_own_xfrm_ignores_the_chain() {
        let slide = tree_of(vec![shape_with_ph(
            "slide#1",
            Some(xfrm(
                Some((100, 200)),
                Some((300, 400)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("title"),
            None,
        )]);
        let layout = tree_of(vec![shape_with_ph(
            "layout#1",
            Some(xfrm(
                Some((999, 999)),
                Some((999, 999)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("title"),
            None,
        )]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert_eq!(scene.shapes[0].device_aabb(), (100, 200, 400, 600));
    }

    #[test]
    fn placeholder_without_xfrm_inherits_from_matching_layout_placeholder_by_type_and_idx() {
        let slide = tree_of(vec![shape_with_ph(
            "slide#title",
            None,
            Some("title"),
            Some(0),
        )]);
        let layout = tree_of(vec![
            shape_with_ph(
                "layout#body",
                Some(xfrm(
                    Some((0, 0)),
                    Some((1, 1)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
                Some("body"),
                Some(1),
            ),
            shape_with_ph(
                "layout#title",
                Some(xfrm(
                    Some((457_200, 274_638)),
                    Some((8_229_600, 1_143_000)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
                Some("title"),
                Some(0),
            ),
        ]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert_eq!(scene.shapes.len(), 1);
        assert!(scene.notes.is_empty());
        assert_eq!(
            scene.shapes[0].device_aabb(),
            (457_200, 274_638, 457_200 + 8_229_600, 274_638 + 1_143_000)
        );
    }

    /// The real-world shape of a picture placeholder: the slide-side
    /// `p:pic` (inserted content) has no `a:xfrm` of its own and must
    /// inherit from its matching `p:sp` placeholder *prompt* in the
    /// layout (layouts/masters never contain a `p:pic` for a placeholder
    /// slot — only the slide-side instance is ever a `p:pic`) — the same
    /// idx-then-type matching/level-walk `Shape::ph` already exercises
    /// above, now proven for `Picture::ph`.
    #[test]
    fn picture_placeholder_without_xfrm_inherits_from_matching_layout_placeholder() {
        let slide = tree_of(vec![picture_with_ph(
            "slide#pic",
            None,
            Some("pic"),
            Some(1),
        )]);
        let layout = tree_of(vec![shape_with_ph(
            "layout#pic",
            Some(xfrm(
                Some((914_400, 914_400)),
                Some((3_048_000, 2_286_000)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("pic"),
            Some(1),
        )]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert_eq!(scene.shapes.len(), 1);
        assert!(scene.notes.is_empty());
        assert_eq!(
            scene.shapes[0].device_aabb(),
            (914_400, 914_400, 914_400 + 3_048_000, 914_400 + 2_286_000)
        );
    }

    #[test]
    fn picture_placeholder_with_own_xfrm_ignores_the_chain() {
        let slide = tree_of(vec![picture_with_ph(
            "slide#pic",
            Some(xfrm(
                Some((100, 200)),
                Some((300, 400)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("pic"),
            None,
        )]);
        let layout = tree_of(vec![shape_with_ph(
            "layout#pic",
            Some(xfrm(
                Some((999, 999)),
                Some((999, 999)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("pic"),
            None,
        )]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert_eq!(scene.shapes[0].device_aabb(), (100, 200, 400, 600));
    }

    #[test]
    fn picture_placeholder_with_no_chain_match_anywhere_is_skipped_and_noted() {
        let slide = tree_of(vec![picture_with_ph("slide#pic", None, Some("pic"), None)]);
        let scene = resolve_scene_with_chain(&slide, None, None, 12_192_000, 6_858_000);
        assert!(scene.shapes.is_empty());
        assert_eq!(
            scene.notes,
            vec![LayoutNote::MissingTransform {
                object_id: ObjectId::from_key("slide#pic")
            }]
        );
    }

    #[test]
    fn placeholder_falls_through_to_master_when_layout_has_no_match() {
        let slide = tree_of(vec![shape_with_ph(
            "slide#title",
            None,
            Some("title"),
            None,
        )]);
        let layout = tree_of(vec![]); // no matching placeholder here
        let master = tree_of(vec![shape_with_ph(
            "master#title",
            Some(xfrm(
                Some((685_800, 457_200)),
                Some((7_772_400, 1_143_000)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("title"),
            None,
        )]);
        let scene =
            resolve_scene_with_chain(&slide, Some(&layout), Some(&master), 12_192_000, 6_858_000);
        assert_eq!(scene.shapes.len(), 1);
        assert_eq!(
            scene.shapes[0].device_aabb(),
            (685_800, 457_200, 685_800 + 7_772_400, 457_200 + 1_143_000)
        );
    }

    #[test]
    fn placeholder_with_no_chain_match_anywhere_is_skipped_and_noted() {
        let slide = tree_of(vec![shape_with_ph(
            "slide#orphan",
            None,
            Some("title"),
            None,
        )]);
        let layout = tree_of(vec![]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert!(scene.shapes.is_empty());
        assert_eq!(
            scene.notes,
            vec![LayoutNote::MissingTransform {
                object_id: ObjectId::from_key("slide#orphan")
            }]
        );
    }

    #[test]
    fn non_placeholder_shape_without_xfrm_is_unaffected_by_chain_presence() {
        let slide = tree_of(vec![shape("slide#plain", None)]);
        let layout = tree_of(vec![shape_with_ph(
            "layout#title",
            Some(xfrm(
                Some((1, 1)),
                Some((1, 1)),
                None,
                None,
                0,
                false,
                false,
            )),
            Some("title"),
            None,
        )]);
        let scene = resolve_scene_with_chain(&slide, Some(&layout), None, 12_192_000, 6_858_000);
        assert!(scene.shapes.is_empty());
        assert_eq!(
            scene.notes,
            vec![LayoutNote::MissingTransform {
                object_id: ObjectId::from_key("slide#plain")
            }]
        );
    }

    // ---- LR-A6: the child-space scale a shape's text box needs -------

    fn group(id_key: &str, grp_xfrm: Xfrm, children: Vec<ShapeNode>) -> ShapeNode {
        ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: Some(SpPr {
                xfrm: Some(grp_xfrm),
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            children,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// A top-level shape is absent from `child_space_scales`, and
    /// `device_ext` hands back its authored `local_ext` with no
    /// arithmetic performed on it at all.
    #[test]
    fn a_top_level_shape_records_no_child_space_scale() {
        let tree = tree_of(vec![shape(
            "top#1",
            Some(xfrm(
                Some((100, 200)),
                Some((300_000, 400_000)),
                None,
                None,
                0,
                false,
                false,
            )),
        )]);
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        assert!(scene.child_space_scales.is_empty());
        assert_eq!(
            scene.device_ext(ObjectId::from_key("top#1")),
            Some((300_000, 400_000))
        );
    }

    /// The byte-identity bar the 117 unscaled grouped corpus slides rest
    /// on: a group whose `chOff`/`chExt` describe exactly its own
    /// `off`/`ext` — the overwhelmingly common authoring — must leave
    /// **no** entry behind, so `device_ext` returns `local_ext` by the
    /// absent-lookup path rather than by multiplying through a scale
    /// that happens to be 1.
    #[test]
    fn a_one_to_one_group_records_no_child_space_scale() {
        let tree = tree_of(vec![group(
            "g#1",
            xfrm(
                Some((914_400, 914_400)),
                Some((1_828_800, 914_400)),
                Some((914_400, 914_400)),
                Some((1_828_800, 914_400)),
                0,
                false,
                false,
            ),
            vec![shape(
                "g#1#c1",
                Some(xfrm(
                    Some((914_400, 914_400)),
                    Some((457_200, 228_600)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
        )]);
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        assert!(
            scene.child_space_scales.is_empty(),
            "a 1:1 child space is not a scale: {:?}",
            scene.child_space_scales
        );
        assert_eq!(
            scene.device_ext(ObjectId::from_key("g#1#c1")),
            Some((457_200, 228_600))
        );
    }

    /// `Test_Examples/pptx/poi_alterman_security.pptx` slide10's own
    /// "Group 3": `ext(3048000x3962400)` over `chExt(1920x2496)` is
    /// 1587.5x on both axes, and its 1920x624 child really occupies
    /// 3048000x990600 EMU of the slide.
    #[test]
    fn a_scaled_groups_child_reports_the_device_extent_it_occupies() {
        let tree = tree_of(vec![group(
            "alterman#g3",
            xfrm(
                Some((609_600, 1_295_400)),
                Some((3_048_000, 3_962_400)),
                Some((288, 864)),
                Some((1_920, 2_496)),
                0,
                false,
                false,
            ),
            vec![shape(
                "alterman#r4",
                Some(xfrm(
                    Some((288, 864)),
                    Some((1_920, 624)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
        )]);
        let scene = resolve_scene(&tree, 9_144_000, 6_858_000);
        let id = ObjectId::from_key("alterman#r4");
        assert_eq!(
            scene.shapes[0].local_ext,
            (1_920, 624),
            "`local_ext` stays the authored child-space extent"
        );
        assert_eq!(
            scene.device_ext(id),
            Some((3_048_000, 990_600)),
            "and the device extent is that extent through the group remap"
        );
        // The device box the geometry half already resolves, independently.
        let (min_x, min_y, max_x, max_y) = scene.shapes[0].device_aabb();
        assert_eq!((max_x - min_x, max_y - min_y), (3_048_000, 990_600));
    }

    /// Nested groups multiply: LR-A6's "outermost-last" composition
    /// applies to the scale half exactly as it does to the full affine.
    #[test]
    fn nested_group_child_space_scales_multiply() {
        let inner = group(
            "n#inner",
            xfrm(
                Some((0, 0)),
                Some((2_000, 2_000)),
                Some((0, 0)),
                Some((1_000, 500)),
                0,
                false,
                false,
            ),
            vec![shape(
                "n#leaf",
                Some(xfrm(
                    Some((0, 0)),
                    Some((100, 100)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
        );
        let tree = tree_of(vec![group(
            "n#outer",
            xfrm(
                Some((0, 0)),
                Some((6_000, 6_000)),
                Some((0, 0)),
                Some((2_000, 2_000)),
                0,
                false,
                false,
            ),
            vec![inner],
        )]);
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        // outer 3x, inner 2x on X and 4x on Y.
        assert_eq!(
            scene.device_ext(ObjectId::from_key("n#leaf")),
            Some((600, 1_200))
        );
    }

    /// LR-A6's degenerate rule already clamps such a group's child
    /// geometry to zero; it contributes no text-box scale on top of
    /// that, so the children keep the authored extent they had before
    /// this table existed.
    #[test]
    fn a_degenerate_child_extent_records_no_child_space_scale() {
        let tree = tree_of(vec![group(
            "d#g",
            xfrm(
                Some((0, 0)),
                Some((1_000, 1_000)),
                Some((0, 0)),
                Some((0, 0)),
                0,
                false,
                false,
            ),
            vec![shape(
                "d#c",
                Some(xfrm(
                    Some((0, 0)),
                    Some((700, 800)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
        )]);
        let scene = resolve_scene(&tree, 12_192_000, 6_858_000);
        assert!(scene.child_space_scales.is_empty());
        assert_eq!(
            scene.device_ext(ObjectId::from_key("d#c")),
            Some((700, 800))
        );
        assert!(scene
            .notes
            .iter()
            .any(|n| matches!(n, LayoutNote::DegenerateChildExtent { .. })));
    }

    /// `resolve_scene_with_chain` is the production entry point; it must
    /// record the same scales `resolve_scene` does, not silently skip
    /// them.
    #[test]
    fn the_chain_aware_walk_records_child_space_scales_too() {
        let tree = tree_of(vec![group(
            "c#g",
            xfrm(
                Some((0, 0)),
                Some((4_000, 4_000)),
                Some((0, 0)),
                Some((1_000, 1_000)),
                0,
                false,
                false,
            ),
            vec![shape(
                "c#c",
                Some(xfrm(
                    Some((0, 0)),
                    Some((250, 250)),
                    None,
                    None,
                    0,
                    false,
                    false,
                )),
            )],
        )]);
        let a = resolve_scene(&tree, 12_192_000, 6_858_000);
        let b = resolve_scene_with_chain(&tree, None, None, 12_192_000, 6_858_000);
        assert_eq!(a.child_space_scales, b.child_space_scales);
        assert_eq!(
            b.device_ext(ObjectId::from_key("c#c")),
            Some((1_000, 1_000))
        );
    }

    /// An ancestor group's **rotation** is deliberately not folded in:
    /// the text inside a rotated group rotates with it, so the box it is
    /// laid out in keeps its own dimensions. Same group, same `chExt`,
    /// `rot` the only difference — the recorded scale must not move.
    #[test]
    fn an_ancestor_groups_rotation_does_not_change_the_recorded_scale() {
        let build = |rot: i32, flip_h: bool| {
            tree_of(vec![group(
                "r#g",
                xfrm(
                    Some((0, 0)),
                    Some((4_000, 8_000)),
                    Some((0, 0)),
                    Some((1_000, 1_000)),
                    rot,
                    flip_h,
                    false,
                ),
                vec![shape(
                    "r#c",
                    Some(xfrm(
                        Some((0, 0)),
                        Some((250, 250)),
                        None,
                        None,
                        0,
                        false,
                        false,
                    )),
                )],
            )])
        };
        let plain = resolve_scene(&build(0, false), 12_192_000, 6_858_000);
        let turned = resolve_scene(&build(5_400_000, true), 12_192_000, 6_858_000);
        assert_eq!(plain.child_space_scales, turned.child_space_scales);
        let id = ObjectId::from_key("r#c");
        assert_eq!(plain.device_ext(id), Some((1_000, 2_000)));
        assert_eq!(turned.device_ext(id), plain.device_ext(id));
    }

    // ---- SPEC-10 DET-REQ-3: `geometry_fingerprint` --------------------

    fn resolved_shape(id_key: &str, off: (i64, i64), ext: (i64, i64)) -> ResolvedShape {
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform: Affine2Fx {
                e: off.0,
                f: off.1,
                ..Affine2Fx::IDENTITY
            },
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        }
    }

    fn scene_of(shapes: Vec<ResolvedShape>) -> ResolvedScene {
        ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes,
            notes: Vec::new(),
            child_space_scales: Vec::new(),
        }
    }

    /// DET-REQ-3's own stated purpose: two *independent* resolutions of
    /// the identical input tree must fingerprint identically. Builds two
    /// entirely separate `ShapeTree` values from scratch (not two
    /// references to the same one) and resolves each independently, so
    /// this exercises `resolve_scene` itself, not just
    /// `geometry_fingerprint` in isolation.
    #[test]
    fn same_input_resolved_independently_twice_yields_identical_fingerprint() {
        fn build() -> ShapeTree {
            tree_of(vec![
                shape(
                    "p1#1",
                    Some(xfrm(
                        Some((838_200, 365_125)),
                        Some((10_515_600, 1_325_563)),
                        None,
                        None,
                        0,
                        false,
                        false,
                    )),
                ),
                shape(
                    "p1#2",
                    Some(xfrm(
                        Some((1_000_000, 2_000_000)),
                        Some((400_000, 200_000)),
                        None,
                        None,
                        5_400_000,
                        true,
                        false,
                    )),
                ),
            ])
        }
        let scene_a = resolve_scene(&build(), 12_192_000, 6_858_000);
        let scene_b = resolve_scene(&build(), 12_192_000, 6_858_000);
        assert_eq!(scene_a.shapes.len(), 2, "sanity: both shapes resolved");
        assert_eq!(
            geometry_fingerprint(&scene_a),
            geometry_fingerprint(&scene_b),
            "two independent resolves of the identical input must fingerprint identically"
        );
    }

    /// A scene with genuinely different content must not collide with the
    /// above — otherwise a constant/degenerate hash would trivially pass
    /// the identical-input test above too.
    #[test]
    fn different_input_yields_a_different_fingerprint() {
        let a = scene_of(vec![resolved_shape("s1", (100, 100), (300, 400))]);
        let b = scene_of(vec![resolved_shape("s1", (100, 100), (300, 401))]);
        assert_ne!(geometry_fingerprint(&a), geometry_fingerprint(&b));
    }

    /// ORDER/STRUCTURE, not just presence: the identical two shapes in a
    /// different relative order must fingerprint differently, since
    /// z-order is observable render behavior (RN-REQ-17) — a reordering
    /// bug with no content change must trip the determinism gate, not
    /// slide past it because "the same shapes are all still present".
    #[test]
    fn geometry_fingerprint_distinguishes_shape_order() {
        let sh_a = resolved_shape("s1", (100, 100), (300, 400));
        let sh_b = resolved_shape("s2", (500, 600), (700, 800));
        let forward = scene_of(vec![sh_a, sh_b]);
        let reversed = scene_of(vec![sh_b, sh_a]);
        assert_ne!(
            geometry_fingerprint(&forward),
            geometry_fingerprint(&reversed),
            "swapping two shapes' order must change the fingerprint"
        );
    }

    /// OVERWRITING an already-populated value, not just filling an absent
    /// one: the *same* shape id, moved from one concrete position to
    /// another concrete position (never `None` at any point) must
    /// fingerprint differently. A hash function that only reacted to a
    /// field going from absent to present (e.g. by keying solely off
    /// which optional fields were set) would pass a presence-only test
    /// while missing this real edit class entirely.
    #[test]
    fn geometry_fingerprint_distinguishes_an_overwritten_translation() {
        let before = scene_of(vec![resolved_shape("shared", (100, 100), (300, 400))]);
        let after = scene_of(vec![resolved_shape("shared", (200, 200), (300, 400))]);
        assert_ne!(
            geometry_fingerprint(&before),
            geometry_fingerprint(&after),
            "moving a shape's already-populated position must change the fingerprint"
        );
    }

    /// `scene.notes` is explicitly out of scope for this hash (see the
    /// function's own doc comment) — pin that as a real, checked decision
    /// rather than an unstated assumption: two scenes with identical
    /// shapes but different notes fingerprint identically.
    #[test]
    fn geometry_fingerprint_is_unaffected_by_notes() {
        let mut with_note = scene_of(vec![resolved_shape("s1", (1, 2), (3, 4))]);
        with_note.notes.push(LayoutNote::MissingTransform {
            object_id: ObjectId::from_key("elsewhere"),
        });
        let without_note = scene_of(vec![resolved_shape("s1", (1, 2), (3, 4))]);
        assert_eq!(
            geometry_fingerprint(&with_note),
            geometry_fingerprint(&without_note)
        );
    }
}
