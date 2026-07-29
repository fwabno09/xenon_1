//! SPEC-04 geometry resolution — raster v0 slice only: axis-aligned
//! device-space rectangles for the P0 shape subset (`p:sp`/`p:pic`/
//! `p:grpSp`/`p:cxnSp`/`p:graphicFrame`), by composing each group's
//! (off, ext, chOff, chExt) affine
//! per LR-A6 (App K B.6/B.60) down to its children, in integer EMU, with
//! [`crate::math::round_emu`] at each composition step (the one rounding
//! site, called once per axis per level — App K B.60's worked example is
//! this module's test oracle).
//!
//! **Deliberately out of scope for this slice** (later tickets, not
//! silently approximated): rotation (`rot`) and flips (`flipH`/`flipV`)
//! — RN-REQ-16's transform stack composes scale/flip, rotate, translate;
//! this module only does the scale/translate half, so a rotated shape's
//! resolved rect here is its *pre-rotation* axis-aligned box, not its
//! true device AABB. Shapes with no `a:xfrm` at all (SPEC-01 §18's
//! inherit/degenerate rule — placeholder inheritance through the master/
//! layout chain is unimplemented) are skipped rather than placed at a
//! fabricated origin — omission, not a wrong answer, per the project's
//! no-invented-data posture.

// Re-exported so downstream crates (xenon-raster) can name `ObjectId`
// without taking their own direct dependency on xenon-model, which the
// ARCH-REQ-1 edge set (layer_check.rs) does not permit for xenon-raster.
pub use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree, SpPr};

/// One shape's resolved device-space (EMU, pre-pixel-conversion) axis-
/// aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedRect {
    /// The shape's derived identity (so callers can cross-reference back
    /// to the model, e.g. for later diagnostic overlays).
    pub id: ObjectId,
    /// Device-space X offset, EMU.
    pub off_x: i64,
    /// Device-space Y offset, EMU.
    pub off_y: i64,
    /// Device-space width, EMU.
    pub ext_cx: i64,
    /// Device-space height, EMU.
    pub ext_cy: i64,
}

/// An affine map from one level's declared (off, ext) to device-space
/// (off, ext): `device = origin + (declared_off - domain_off) * scale`,
/// `device_ext = declared_ext * scale`, where `scale` is the unreduced
/// ratio `range_ext / domain_ext` per axis (LR-A6). Identity at the root
/// (top-level shapes' off/ext in `p:spTree` are already device space).
#[derive(Debug, Clone, Copy)]
struct Transform {
    origin_x: i64,
    origin_y: i64,
    domain_off_x: i64,
    domain_off_y: i64,
    domain_ext_x: i64,
    domain_ext_y: i64,
    range_ext_x: i64,
    range_ext_y: i64,
}

impl Transform {
    const IDENTITY: Transform = Transform {
        origin_x: 0,
        origin_y: 0,
        domain_off_x: 0,
        domain_off_y: 0,
        domain_ext_x: 1,
        domain_ext_y: 1,
        range_ext_x: 1,
        range_ext_y: 1,
    };

    /// Map one declared (off, ext) through this transform (LR-A6: one
    /// `round_emu` call per axis per composition step, App K B.60).
    fn apply(&self, off_x: i64, off_y: i64, ext_cx: i64, ext_cy: i64) -> (i64, i64, i64, i64) {
        let dx = crate::math::round_emu(
            i128::from(off_x - self.domain_off_x) * i128::from(self.range_ext_x),
            i128::from(self.domain_ext_x),
        );
        let dy = crate::math::round_emu(
            i128::from(off_y - self.domain_off_y) * i128::from(self.range_ext_y),
            i128::from(self.domain_ext_y),
        );
        let dcx = crate::math::round_emu(
            i128::from(ext_cx) * i128::from(self.range_ext_x),
            i128::from(self.domain_ext_x),
        );
        let dcy = crate::math::round_emu(
            i128::from(ext_cy) * i128::from(self.range_ext_y),
            i128::from(self.domain_ext_y),
        );
        (self.origin_x + dx, self.origin_y + dy, dcx, dcy)
    }

    /// The transform a group's children see, given the group's own
    /// resolved device (off, ext) and its declared (chOff, chExt) —
    /// LR-A6's degenerate rule: zero/negative chExt clamps that axis'
    /// scale to 0 (never a division by zero or a negative-size rect)
    /// rather than emitting a diagnostic, which this v0 slice does not
    /// yet plumb.
    fn child_transform(
        device: (i64, i64, i64, i64),
        ch_off: (i64, i64),
        ch_ext: (i64, i64),
    ) -> Transform {
        let (device_off_x, device_off_y, device_ext_cx, device_ext_cy) = device;
        let (ch_off_x, ch_off_y) = ch_off;
        let (ch_ext_cx, ch_ext_cy) = ch_ext;
        Transform {
            origin_x: device_off_x,
            origin_y: device_off_y,
            domain_off_x: ch_off_x,
            domain_off_y: ch_off_y,
            domain_ext_x: if ch_ext_cx > 0 { ch_ext_cx } else { 1 },
            domain_ext_y: if ch_ext_cy > 0 { ch_ext_cy } else { 1 },
            range_ext_x: if ch_ext_cx > 0 { device_ext_cx } else { 0 },
            range_ext_y: if ch_ext_cy > 0 { device_ext_cy } else { 0 },
        }
    }
}

/// `(x, y, cx, cy)` in EMU — an offset+extent pair, named to keep
/// multi-tuple return types below clippy's complexity threshold.
type OffExt = (i64, i64, i64, i64);
/// `(x, y)` in EMU.
type Point = (i64, i64);

/// A group/shape's own (off, ext) plus, for groups, its (chOff, chExt)
/// child-space declaration — fetched together so the caller never needs
/// a second, fallible lookup into the same `xfrm` (the `expect`-free
/// alternative to re-deriving it after `off_ext` already proved it
/// `Some`).
fn off_ext_and_child_space(sp_pr: &Option<SpPr>) -> Option<(OffExt, Point, Point)> {
    let xfrm = sp_pr.as_ref()?.xfrm.as_ref()?;
    let o = xfrm.off_emu();
    let e = xfrm.ext_emu();
    let ch_off = xfrm.ch_off.as_ref().map_or((0, 0), |p| (p.x, p.y));
    let ch_ext = xfrm.ch_ext.as_ref().map_or((e.cx, e.cy), |s| (s.cx, s.cy));
    Some(((o.x, o.y, e.cx, e.cy), ch_off, ch_ext))
}

fn off_ext(sp_pr: &Option<SpPr>) -> Option<(i64, i64, i64, i64)> {
    let xfrm = sp_pr.as_ref()?.xfrm.as_ref()?;
    let o = xfrm.off_emu();
    let e = xfrm.ext_emu();
    Some((o.x, o.y, e.cx, e.cy))
}

fn walk(nodes: &[ShapeNode], parent: &Transform, out: &mut Vec<ResolvedRect>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some((x, y, cx, cy)) = off_ext(&s.sp_pr) {
                    let (dx, dy, dcx, dcy) = parent.apply(x, y, cx, cy);
                    out.push(ResolvedRect {
                        id: s.id,
                        off_x: dx,
                        off_y: dy,
                        ext_cx: dcx,
                        ext_cy: dcy,
                    });
                }
            }
            ShapeNode::Picture(p) => {
                if let Some((x, y, cx, cy)) = off_ext(&p.sp_pr) {
                    let (dx, dy, dcx, dcy) = parent.apply(x, y, cx, cy);
                    out.push(ResolvedRect {
                        id: p.id,
                        off_x: dx,
                        off_y: dy,
                        ext_cx: dcx,
                        ext_cy: dcy,
                    });
                }
            }
            ShapeNode::GraphicFrame(gf) => {
                if let Some(xfrm) = gf.xfrm.as_ref() {
                    let o = xfrm.off_emu();
                    let e = xfrm.ext_emu();
                    let (dx, dy, dcx, dcy) = parent.apply(o.x, o.y, e.cx, e.cy);
                    out.push(ResolvedRect {
                        id: gf.id,
                        off_x: dx,
                        off_y: dy,
                        ext_cx: dcx,
                        ext_cy: dcy,
                    });
                }
            }
            ShapeNode::Group(g) => {
                let Some(((x, y, cx, cy), ch_off, ch_ext)) = off_ext_and_child_space(&g.grp_sp_pr)
                else {
                    continue; // no xfrm: group (and its children) unplaceable in v0
                };
                let (dx, dy, dcx, dcy) = parent.apply(x, y, cx, cy);
                out.push(ResolvedRect {
                    id: g.id,
                    off_x: dx,
                    off_y: dy,
                    ext_cx: dcx,
                    ext_cy: dcy,
                });
                let child_transform =
                    Transform::child_transform((dx, dy, dcx, dcy), ch_off, ch_ext);
                walk(&g.children, &child_transform, out);
            }
        }
    }
}

/// Resolve every placeable shape in a part's top-level shape tree to its
/// device-space (EMU) axis-aligned rectangle, flattening group nesting of
/// any depth (LR-A6). Order matches document/z-order (`ShapeTree::shapes`
/// is already z-ordered; this function never reorders).
#[must_use]
pub fn resolve_shape_rects(tree: &ShapeTree) -> Vec<ResolvedRect> {
    let mut out = Vec::new();
    walk(&tree.shapes, &Transform::IDENTITY, &mut out);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn identity_transform_is_a_no_op() {
        let (x, y, cx, cy) = Transform::IDENTITY.apply(100, 200, 300, 400);
        assert_eq!((x, y, cx, cy), (100, 200, 300, 400));
    }

    /// App K B.60's worked example, transcribed as the group-flatten
    /// oracle: group off(914400,914400) ext(1828800x914400)
    /// chOff(0,0) chExt(3657600x1828800); child off(1828800,0)
    /// ext(914400x914400) -> expected device off(1828800,914400)
    /// ext(457200,457200).
    #[test]
    fn group_flatten_matches_b60_worked_example() {
        let group_off = (914_400i64, 914_400i64);
        let group_ext = (1_828_800i64, 914_400i64);
        let ch_off = (0i64, 0i64);
        let ch_ext = (3_657_600i64, 1_828_800i64);

        let (gdx, gdy, gdcx, gdcy) =
            Transform::IDENTITY.apply(group_off.0, group_off.1, group_ext.0, group_ext.1);
        assert_eq!(
            (gdx, gdy, gdcx, gdcy),
            (914_400, 914_400, 1_828_800, 914_400)
        );

        let child_transform = Transform::child_transform((gdx, gdy, gdcx, gdcy), ch_off, ch_ext);

        let child_off = (1_828_800i64, 0i64);
        let child_ext = (914_400i64, 914_400i64);
        let (cdx, cdy, cdcx, cdcy) =
            child_transform.apply(child_off.0, child_off.1, child_ext.0, child_ext.1);

        assert_eq!((cdx, cdy), (1_828_800, 914_400));
        assert_eq!((cdcx, cdcy), (457_200, 457_200));
    }

    #[test]
    fn degenerate_child_extent_clamps_to_zero_not_panic() {
        let t = Transform::child_transform((0, 0, 100, 100), (0, 0), (0, 0));
        let (_, _, cx, cy) = t.apply(0, 0, 50, 50);
        assert_eq!((cx, cy), (0, 0));
    }
}
