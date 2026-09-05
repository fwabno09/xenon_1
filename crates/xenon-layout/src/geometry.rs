//! SPEC-04 geometry resolution — raster v0 slice only: axis-aligned
//! device-space rectangles for the P0 shape subset (`p:sp`/`p:pic`/
//! `p:grpSp`/`p:cxnSp`/`p:graphicFrame`), by composing each group's
//! (off, ext, chOff, chExt) affine
//! per LR-A6 (App K B.6/B.60) down to its children, in integer EMU, with
//! [`crate::math::round_emu`] at each composition step (the one rounding
//! site, called once per axis per level — App K B.60's worked example is
//! this module's test oracle).
//!
//! **Rotation, precisely scoped.** The affine composition above is still
//! the scale/translate half of RN-REQ-16's transform stack only: a
//! *group's* own `rot` is not folded into the transform its children see,
//! and `off_x/off_y/ext_cx/ext_cy` remain the shape's pre-rotation
//! axis-aligned box. What this module *does* now carry is each shape's
//! own declared `a:xfrm@rot` ([`ResolvedRect::rot_60kdeg`], a verbatim
//! copy of [`xenon_model::tree::Xfrm::rot_60kdeg`], not re-derived), plus
//! [`ResolvedRect::rotated_aabb`], which turns that pair into the true
//! axis-aligned bounding box of the rotated shape. Consumers that must
//! test a shape's *rotated* footprint (SPEC-06's edge-case table row
//! "Rotated shape off-slide test & test uses the rotated bounding box &
//! off-slide rule") call `rotated_aabb()`; consumers that want the
//! authored box keep reading the fields directly, unchanged. Flips
//! (`flipH`/`flipV`) are still not carried here — they are reflections
//! about the box's own centre axes and so never change a rotated AABB,
//! which is why their absence costs `rotated_aabb` nothing. The
//! full-fidelity path, including ancestor-group rotation, remains
//! [`crate::scene::resolve_scene`] / [`crate::scene::ResolvedShape::
//! device_aabb`]. Shapes with no `a:xfrm` at all (SPEC-01 §18's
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
    /// The shape's **own** declared `a:xfrm@rot` in 60000ths of a degree,
    /// copied verbatim from [`xenon_model::tree::Xfrm::rot_60kdeg`] ("as
    /// authored", any `i32`, not normalized here — [`crate::affine::
    /// sincos_60kdeg`] normalizes at use). Ancestor groups' own `rot` is
    /// *not* summed in (see this module's doc comment): this is
    /// provenance carried alongside the axis-aligned resolution, not a
    /// re-derived composed rotation. `0` for a shape whose `a:xfrm` omits
    /// `@rot` — the ECMA default, which the lift already applies.
    pub rot_60kdeg: i32,
}

impl ResolvedRect {
    /// The smallest axis-aligned rectangle covering this rect after it is
    /// rotated by [`Self::rot_60kdeg`] about its own centre, as a
    /// `ResolvedRect` with the same [`Self::id`] and `rot_60kdeg: 0` (the
    /// result *is* axis-aligned, so the operation is idempotent).
    ///
    /// SPEC-06's edge-case table row — "Rotated shape off-slide test &
    /// test uses the rotated bounding box & off-slide rule" — is the
    /// requirement this exists to serve: rotating a box about its centre
    /// generally *grows* its axis-aligned extent, so a shape whose
    /// authored rect sits inside the slide can still have rotated corners
    /// hanging off it.
    ///
    /// **Arithmetic (no floats — ARCH-REQ-18 / LR-INV-2).** The standard
    /// result for a `w x h` box at angle `theta` is `w' = |w cos| +
    /// |h sin|`, `h' = |w sin| + |h cos|`, on the same centre. Both
    /// factors come from [`crate::affine::sincos_60kdeg`]'s committed
    /// Q16.16 table (App K B.6), and each axis makes exactly **two**
    /// [`crate::math::round_emu`] calls — the one rounding site
    /// (ARCH-REQ-18 / App K B.46): one for the extent (`/ FX_ONE`) and
    /// one for the offset, computed in doubled units as
    /// `(2*off + ext - ext') / 2` so the centre's own halving never
    /// rounds twice.
    ///
    /// **Exactness, and where it stops.** At `rot_60kdeg == 0` (and at any
    /// exact multiple of a full circle) `sincos` is `(0, FX_ONE)`, so
    /// `ext' == ext` by exact division and `off' == round_emu(2*off, 2)
    /// == off`: the whole function is a *bit-exact identity*, not an
    /// approximation — that is what keeps every unrotated shape in the
    /// existing corpus byte-identical (pinned by
    /// `zero_rotation_aabb_is_a_bit_exact_identity`). The same holds at
    /// 90/180/270 degrees, where the table entries are exactly `0` and
    /// `+-FX_ONE`, up to a single half-EMU tie when `ext_cx - ext_cy` is
    /// odd. Elsewhere two documented approximations apply, both inherited
    /// rather than introduced: `sincos_60kdeg` quantizes the angle to the
    /// nearest 0.25 degree table step (its own doc comment), and the
    /// Q16.16 factors themselves carry ~1/65536 relative error. Neither
    /// is a rounding site of this function's own making.
    ///
    /// Flips are deliberately not a parameter: `flipH`/`flipV` reflect the
    /// box about its own centre axes and map it onto itself, so they
    /// cannot change this bounding box.
    #[must_use]
    pub fn rotated_aabb(&self) -> ResolvedRect {
        let (sin_fx, cos_fx) = crate::affine::sincos_60kdeg(self.rot_60kdeg);
        let (sin_fx, cos_fx) = (i128::from(sin_fx), i128::from(cos_fx));
        let (w, h) = (i128::from(self.ext_cx), i128::from(self.ext_cy));
        let fx_one = i128::from(crate::affine::FX_ONE);

        let ext_cx = crate::math::round_emu((w * cos_fx).abs() + (h * sin_fx).abs(), fx_one);
        let ext_cy = crate::math::round_emu((w * sin_fx).abs() + (h * cos_fx).abs(), fx_one);
        let off_x = crate::math::round_emu(2 * i128::from(self.off_x) + w - i128::from(ext_cx), 2);
        let off_y = crate::math::round_emu(2 * i128::from(self.off_y) + h - i128::from(ext_cy), 2);

        ResolvedRect {
            id: self.id,
            off_x,
            off_y,
            ext_cx,
            ext_cy,
            rot_60kdeg: 0,
        }
    }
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
fn off_ext_and_child_space(sp_pr: &Option<SpPr>) -> Option<(OffExt, i32, Point, Point)> {
    let xfrm = sp_pr.as_ref()?.xfrm.as_ref()?;
    let o = xfrm.off_emu();
    let e = xfrm.ext_emu();
    let ch_off = xfrm.ch_off.as_ref().map_or((0, 0), |p| (p.x, p.y));
    let ch_ext = xfrm.ch_ext.as_ref().map_or((e.cx, e.cy), |s| (s.cx, s.cy));
    Some(((o.x, o.y, e.cx, e.cy), xfrm.rot_60kdeg, ch_off, ch_ext))
}

/// The shape's own `(off, ext)` plus its own declared `@rot` — one lookup
/// into the same `a:xfrm`, so the rotation can never disagree with the
/// box it belongs to.
fn off_ext_rot(sp_pr: &Option<SpPr>) -> Option<(OffExt, i32)> {
    let xfrm = sp_pr.as_ref()?.xfrm.as_ref()?;
    let o = xfrm.off_emu();
    let e = xfrm.ext_emu();
    Some(((o.x, o.y, e.cx, e.cy), xfrm.rot_60kdeg))
}

fn walk(nodes: &[ShapeNode], parent: &Transform, out: &mut Vec<ResolvedRect>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(((x, y, cx, cy), rot)) = off_ext_rot(&s.sp_pr) {
                    let (dx, dy, dcx, dcy) = parent.apply(x, y, cx, cy);
                    out.push(ResolvedRect {
                        id: s.id,
                        off_x: dx,
                        off_y: dy,
                        ext_cx: dcx,
                        ext_cy: dcy,
                        rot_60kdeg: rot,
                    });
                }
            }
            ShapeNode::Picture(p) => {
                if let Some(((x, y, cx, cy), rot)) = off_ext_rot(&p.sp_pr) {
                    let (dx, dy, dcx, dcy) = parent.apply(x, y, cx, cy);
                    out.push(ResolvedRect {
                        id: p.id,
                        off_x: dx,
                        off_y: dy,
                        ext_cx: dcx,
                        ext_cy: dcy,
                        rot_60kdeg: rot,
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
                        rot_60kdeg: xfrm.rot_60kdeg,
                    });
                }
            }
            ShapeNode::Group(g) => {
                let Some(((x, y, cx, cy), rot, ch_off, ch_ext)) =
                    off_ext_and_child_space(&g.grp_sp_pr)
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
                    rot_60kdeg: rot,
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

    fn rect(off_x: i64, off_y: i64, ext_cx: i64, ext_cy: i64, rot_60kdeg: i32) -> ResolvedRect {
        ResolvedRect {
            id: ObjectId::from_key("r"),
            off_x,
            off_y,
            ext_cx,
            ext_cy,
            rot_60kdeg,
        }
    }

    /// The whole existing corpus depends on this: an unrotated shape's
    /// rotated AABB must be the *same four numbers*, not "close enough".
    /// Covers odd extents and negative offsets (the two places a stray
    /// `/2` would show up) and the full-circle aliases, which normalize to
    /// zero before the table lookup.
    #[test]
    fn zero_rotation_aabb_is_a_bit_exact_identity() {
        let boxes = [
            (0i64, 0i64, 0i64, 0i64),
            (914_400, 914_400, 6_096_000, 1_143_000),
            (0, 0, 12_192_000, 6_858_000),
            (-500_000, -200_001, 1_000_001, 999_999), // odd extents
            (1, 1, 1, 1),
            (7_777_777, 3_333_333, 5, 3),
        ];
        for rot in [0i32, 21_600_000, -21_600_000, 43_200_000] {
            for &(x, y, cx, cy) in &boxes {
                let r = rect(x, y, cx, cy, rot);
                let aabb = r.rotated_aabb();
                assert_eq!(
                    (aabb.off_x, aabb.off_y, aabb.ext_cx, aabb.ext_cy),
                    (x, y, cx, cy),
                    "rot={rot} must be a bit-exact identity for box {:?}",
                    (x, y, cx, cy)
                );
                assert_eq!(aabb.id, r.id, "identity must survive");
                assert_eq!(aabb.rot_60kdeg, 0, "the AABB is itself axis-aligned");
            }
        }
    }

    /// 90/180/270 degrees are the arithmetic anchors: the table entries
    /// there are exactly `0` and `+-FX_ONE`, so the expected AABB is
    /// hand-computable with no fixed-point slack at all. A 400000x200000
    /// box centred at (1200000, 1100000): at 90/270 it occupies a
    /// 200000x400000 AABB on the same centre; at 180 it is unchanged.
    #[test]
    fn cardinal_rotations_are_exact_arithmetic_anchors() {
        let r = |rot| rect(1_000_000, 1_000_000, 400_000, 200_000, rot);
        // centre = (1000000 + 200000, 1000000 + 100000) = (1200000, 1100000)
        for rot in [5_400_000i32, 16_200_000] {
            let a = r(rot).rotated_aabb();
            assert_eq!(
                (a.off_x, a.off_y, a.ext_cx, a.ext_cy),
                (1_100_000, 900_000, 200_000, 400_000),
                "rot={rot} (90/270 deg) must swap the extents about the same centre"
            );
        }
        let a180 = r(10_800_000).rotated_aabb();
        assert_eq!(
            (a180.off_x, a180.off_y, a180.ext_cx, a180.ext_cy),
            (1_000_000, 1_000_000, 400_000, 200_000),
            "180 deg maps the box onto itself"
        );
    }

    /// The result is axis-aligned by construction (`rot_60kdeg: 0`), so
    /// applying the operation twice must change nothing the second time.
    #[test]
    fn rotated_aabb_is_idempotent() {
        for rot in [0i32, 427_443, 2_700_000, 5_400_000, 10_800_000, -1_234_567] {
            let once = rect(1_000_000, 500_000, 3_000_000, 700_000, rot).rotated_aabb();
            assert_eq!(once.rotated_aabb(), once, "rot={rot}");
        }
    }

    /// A 45-degree rotation is the classic growth case: a `w x w` square
    /// rotated 45 degrees has an AABB of side `w * sqrt(2)`. Checked as a
    /// bound (the Q16.16 table's own ~1/65536 slack is documented on
    /// [`ResolvedRect::rotated_aabb`], so this pins the value to within a
    /// few hundred EMU of the exact real number rather than pretending to
    /// exactness the fixed-point path does not have).
    #[test]
    fn forty_five_degrees_grows_a_square_by_root_two() {
        let side = 1_000_000i64;
        let a = rect(0, 0, side, side, 2_700_000).rotated_aabb();
        let expected = 1_414_214i64; // 1e6 * sqrt(2), nearest EMU
        assert!(
            (a.ext_cx - expected).abs() <= 100 && (a.ext_cy - expected).abs() <= 100,
            "45-degree AABB of a {side} EMU square should be ~{expected} EMU, got {a:?}"
        );
        // ...and it stays centred on the original centre (500000, 500000).
        // Compared in doubled units, because an odd AABB extent puts the
        // centre on a half-EMU and `round_emu`'s half-away-from-zero rule
        // then legitimately lands one EMU off a truncating `/2`.
        assert!(
            (2 * a.off_x + a.ext_cx - 1_000_000).abs() <= 1,
            "x centre moved: {a:?}"
        );
        assert!(
            (2 * a.off_y + a.ext_cy - 1_000_000).abs() <= 1,
            "y centre moved: {a:?}"
        );
    }

    /// The plumbing half: a shape's own `a:xfrm@rot` must survive the walk
    /// onto its [`ResolvedRect`], verbatim and un-normalized, for every
    /// node kind the walk places -- and an ancestor group's rotation must
    /// *not* be summed into a child's (this module resolves the
    /// scale/translate half only; see its doc comment).
    #[test]
    fn resolve_shape_rects_carries_each_shapes_own_declared_rotation() {
        use xenon_model::tree::{ChildRef, Shape, SpPr, UnknownBag};

        let at = || ChildRef {
            ordinal: 0,
            node: 0,
        };
        let xfrm = |off: (i64, i64), ext: (i64, i64), rot: i32| xenon_model::tree::Xfrm {
            rot_60kdeg: rot,
            flip_h: false,
            flip_v: false,
            off: Some(xenon_model::tree::PointEl {
                x: off.0,
                y: off.1,
                unknown_attrs: vec![],
                at: at(),
            }),
            ext: Some(xenon_model::tree::SizeEl {
                cx: ext.0,
                cy: ext.1,
                unknown_attrs: vec![],
                at: at(),
            }),
            ch_off: None,
            ch_ext: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let shape = |key: &str, off, ext, rot| {
            ShapeNode::Shape(Shape {
                id: ObjectId::from_key(key),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                sp_pr: Some(SpPr {
                    xfrm: Some(xfrm(off, ext, rot)),
                    unknown_attrs: vec![],
                    unknown: UnknownBag::default(),
                    at: at(),
                }),
                body: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            })
        };

        let tree = ShapeTree {
            shapes: vec![
                shape("rot", (100, 200), (300, 400), 427_443),
                shape("flat", (0, 0), (10, 10), 0),
                shape("neg", (0, 0), (10, 10), -5_400_000),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let rects = resolve_shape_rects(&tree);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].rot_60kdeg, 427_443, "as authored, not quantized");
        assert_eq!(rects[1].rot_60kdeg, 0);
        assert_eq!(
            rects[2].rot_60kdeg, -5_400_000,
            "negative rot is carried verbatim, not normalized here"
        );
        // ...and the axis-aligned numbers are untouched by any of it.
        assert_eq!(
            (
                rects[0].off_x,
                rects[0].off_y,
                rects[0].ext_cx,
                rects[0].ext_cy
            ),
            (100, 200, 300, 400)
        );
    }
}
