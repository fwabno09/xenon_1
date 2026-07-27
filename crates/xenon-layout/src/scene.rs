//! SPEC-04 resolved-scene output (LR-REQ-13/14/15; LR-A6/A7; LR-INV-1/4):
//! flattens the P0 shape tree (`p:sp`/`p:pic`/`p:grpSp`, any nesting depth)
//! into a flat, z-ordered `Vec<ResolvedShape>` — group nesting does not
//! survive into the resolved scene (LR-A7's reference pseudocode:
//! `flatten_z(slide.shapes)`), each shape carrying the single composed
//! [`crate::affine::Affine2Fx`] that maps its own authored `(off, ext)`
//! frame to absolute slide-EMU space, including every ancestor group's
//! child-remap *and* rotation/flip (App K B.6's full nested composition —
//! not just the scale/translate half).
//!
//! Pure function of its input (LR-INV-1/4): no model mutation, no ambient
//! state, no floats. A shape (or group) with `xfrm: None` has no resolved
//! geometry — SPEC-01 §18's inherit/degenerate rule (placeholder
//! inheritance through the master/layout chain is a future ticket, not
//! this one): it is *skipped*, not placed at a fabricated origin, and a
//! [`LayoutNote::MissingTransform`] records the fact for callers that want
//! it (the "diagnosed or skipped, your call" instruction — this module
//! does both). A group with no transform drops its entire subtree (there
//! is no frame to place its children in).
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

use crate::affine::{child_remap_transform, normalize_rot_60k, shape_local_transform, Affine2Fx};
// Re-exported (not just `use`d): xenon-raster consumes `ResolvedShape` by
// value and needs to name `ObjectId` (e.g. for `src` field access /
// diagnostics correlation, RN-REQ-3) without its own direct dependency on
// xenon-model, which the ARCH-REQ-1 edge set (layer_check.rs) does not
// permit for xenon-raster (xenon-raster -> xenon-layout only).
pub use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree, SpPr};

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
}

/// Resolve one part's shape tree (LR-A7's `layout_slide` driver, geometry
/// half only — no text/style/autofit in this slice).
#[must_use]
pub fn resolve_scene(tree: &ShapeTree, slide_w_emu: i64, slide_h_emu: i64) -> ResolvedScene {
    let mut shapes = Vec::new();
    let mut notes = Vec::new();
    walk(&tree.shapes, &Affine2Fx::IDENTITY, &mut shapes, &mut notes);
    ResolvedScene {
        slide_w_emu,
        slide_h_emu,
        shapes,
        notes,
    }
}

fn walk(
    nodes: &[ShapeNode],
    incoming: &Affine2Fx,
    out: &mut Vec<ResolvedShape>,
    notes: &mut Vec<LayoutNote>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) => resolve_leaf(s.id, &s.sp_pr, incoming, out, notes),
            ShapeNode::Picture(p) => resolve_leaf(p.id, &p.sp_pr, incoming, out, notes),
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
                walk(&g.children, &children_incoming, out, notes);
            }
        }
    }
}

fn resolve_leaf(
    id: ObjectId,
    sp_pr: &Option<SpPr>,
    incoming: &Affine2Fx,
    out: &mut Vec<ResolvedShape>,
    notes: &mut Vec<LayoutNote>,
) {
    let Some(xfrm) = sp_pr_xfrm(sp_pr) else {
        notes.push(LayoutNote::MissingTransform { object_id: id });
        return;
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

fn sp_pr_xfrm(sp_pr: &Option<SpPr>) -> Option<&xenon_model::tree::Xfrm> {
    sp_pr.as_ref()?.xfrm.as_ref()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::object_id::ObjectId;
    use xenon_model::tree::{ChildRef, PointEl, Shape, SizeEl, UnknownBag, Xfrm};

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
}
