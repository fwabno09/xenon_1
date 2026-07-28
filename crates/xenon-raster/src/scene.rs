//! SPEC-05 retained scene graph — deliberately narrow first slice: only
//! the `Group` and `Path` node kinds of the full `SceneNode` enum
//! (`Group | Path | GlyphRun | ImagePoster | Fill | Clip`, App K/SPEC-05
//! §3's data-structure table). No text, images, gradients, or clips exist
//! in this slice's model input, so their node kinds are simply not built
//! yet — not stubbed with fake data (DM-REQ-8's "subset membership changes
//! what can be said, never whether content survives" posture, applied to
//! the scene graph).
//!
//! **Honesty note (this slice's biggest simplification):** every `Path`
//! here is the shape's true resolved quadrilateral
//! (`ResolvedShape::device_corners`, from `xenon-layout::scene` —
//! RN-REQ-16), painted as either that quad's outline or (new:
//! [`build_scene_with_kinds`]) the ellipse inscribed in that same quad
//! — the two `prstGeom` presets App K B.9's 187-preset evaluator would
//! produce exactly (a `rect`/`ellipse` `prstGeom` *is* its bounding box
//! / inscribed ellipse, no further path math needed, other than
//! honoring rotation/flip for both), picked out as a deliberately tiny,
//! honest first slice of that future ticket rather than claiming any of
//! the other 185 presets. `build_scene` (no kinds) still renders
//! everything as a rectangle, unchanged, for callers with no shape-kind
//! data to supply.

use xenon_layout::math::{emu_to_px_scaled, SCALE_FX_ONE};
use xenon_layout::scene::{ObjectId, ResolvedScene};

/// Which `prstGeom` this slice can tell apart and paint distinctly (App
/// K B.9's 187-preset table, this slice's tiny opening corner: `rect`
/// and `ellipse` are exactly their bounding box / inscribed ellipse,
/// with no path math beyond what geometry resolution already produces).
/// Every other preset (and `custGeom`) renders as [`PathKind::Rect`] —
/// its bounding box, same as before this ticket — not a wrong shape, an
/// honest under-approximation recorded here rather than silently
/// invented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathKind {
    /// The shape's true (possibly rotated/flipped) quadrilateral itself
    /// (also every unrecognized/unimplemented preset's fallback).
    #[default]
    Rect,
    /// The ellipse inscribed in the shape's true quadrilateral (`prstGeom
    /// prst="ellipse"`) — a true rotated ellipse when the shape (or an
    /// ancestor group) is rotated/flipped, not the ellipse inscribed in
    /// its unrotated bounding box.
    Ellipse,
}

/// One retained-scene node (SPEC-05 §3's table, `Group`/`Path` only).
#[derive(Debug, Clone, PartialEq)]
pub enum SceneNode {
    /// Children in z-order (RN-REQ-1); `transform` is this slice's
    /// identity placeholder (rotation is already baked into each child
    /// `Path`'s device-pixel rect via `xenon-layout`'s AABB — see the
    /// module docs' honesty note; a future ticket that draws true rotated
    /// quads instead of AABBs is what gives this field real content).
    Group {
        /// Child nodes, in paint order.
        children: Vec<SceneNode>,
    },
    /// A stroked (and optionally filled) shape in device pixels (RN-INV-2
    /// mapping, scale 1.0), `src` correlating back to the model (RN-REQ-3).
    Path {
        /// Device-pixel-space bounding rect: `(x, y, width, height)`,
        /// already `round_emu`-mapped from EMU. For a rotated shape this
        /// is the *axis-aligned bounding box* of `quad_px`, not the true
        /// (slanted) outline — both `PathKind::Rect` and
        /// `PathKind::Ellipse`'s renderers use `quad_px` instead so
        /// rotation renders correctly (RN-REQ-16); this field is kept
        /// for diagnostics/tests and any future consumer that genuinely
        /// wants the AABB rather than the true quad.
        rect_px: (i64, i64, i64, i64),
        /// The shape's four device-pixel corners in perimeter order
        /// (top-left, top-right, bottom-right, bottom-left — a valid,
        /// non-self-intersecting polygon winding), from
        /// [`xenon_layout::scene::ResolvedShape::device_corners`] mapped
        /// through `emu_to_px` per coordinate. Equal to `rect_px`'s four
        /// corners when the shape (and every ancestor group) carries no
        /// rotation/flip; the true rotated quad otherwise.
        quad_px: [(i64, i64); 4],
        /// The originating shape's identity (RN-REQ-3 diagnostics
        /// correlation).
        src: xenon_layout::scene::ResolvedShape,
        /// Which geometry to paint (see [`PathKind`]).
        kind: PathKind,
    },
}

/// Build the retained scene graph from a resolved slide (RN-INV-2: the
/// EMU-to-pixel mapping is applied exactly once, here, at drawable
/// construction — `px = round_emu(emu, 9525)` at the default 96 DPI,
/// render-scale `k` hardcoded to 1.0 for this slice, App K B.10). Every
/// shape paints as [`PathKind::Rect`] — see [`build_scene_with_kinds`]
/// for a caller that can distinguish `ellipse`.
#[must_use]
pub fn build_scene(resolved: &ResolvedScene) -> SceneNode {
    build_scene_with_kinds(resolved, &[])
}

/// Like [`build_scene`], but shapes whose `ObjectId` appears in `kinds`
/// paint as that [`PathKind`] instead of the default [`PathKind::Rect`]
/// (a linear scan against `kinds` per shape — no `HashMap`, App K B.2,
/// same posture as [`crate::render::render_scene_png_with_fills`]'s fill
/// table). Render scale fixed at 1.0 — see
/// [`build_scene_with_kinds_and_scale`] for the render-scale-aware
/// sibling.
#[must_use]
pub fn build_scene_with_kinds(
    resolved: &ResolvedScene,
    kinds: &[(ObjectId, PathKind)],
) -> SceneNode {
    build_scene_with_kinds_and_scale(resolved, kinds, SCALE_FX_ONE)
}

/// Like [`build_scene_with_kinds`], but the EMU-to-pixel mapping applies
/// `scale_fx` (App K B.10/B.52's render-scale `k`, Q16.16 fixed point —
/// [`xenon_layout::math::parse_scale_fx`] produces one from the
/// documented decimal-string grammar) instead of the fixed 1.0 every
/// other builder in this crate still uses. `scale_fx =
/// `[`SCALE_FX_ONE`]` is byte-identical to [`build_scene_with_kinds`]
/// (proven by `xenon-layout`'s own `emu_to_px_scaled`-vs-`emu_to_px`
/// equivalence test, reused transitively here rather than re-proven).
#[must_use]
pub fn build_scene_with_kinds_and_scale(
    resolved: &ResolvedScene,
    kinds: &[(ObjectId, PathKind)],
    scale_fx: i64,
) -> SceneNode {
    let children = resolved
        .shapes
        .iter()
        .map(|shape| {
            let (min_x, min_y, max_x, max_y) = shape.device_aabb();
            let x = emu_to_px_scaled(min_x, scale_fx);
            let y = emu_to_px_scaled(min_y, scale_fx);
            let w = emu_to_px_scaled(max_x, scale_fx) - x;
            let h = emu_to_px_scaled(max_y, scale_fx) - y;
            // device_corners() is [TL, TR, BL, BR] (the input-box corner
            // order); reorder to perimeter order [TL, TR, BR, BL] so a
            // path built by visiting these in order never self-
            // intersects (a "bowtie" would result from the raw order).
            let raw = shape.device_corners();
            let quad_px = [
                (
                    emu_to_px_scaled(raw[0].0, scale_fx),
                    emu_to_px_scaled(raw[0].1, scale_fx),
                ),
                (
                    emu_to_px_scaled(raw[1].0, scale_fx),
                    emu_to_px_scaled(raw[1].1, scale_fx),
                ),
                (
                    emu_to_px_scaled(raw[3].0, scale_fx),
                    emu_to_px_scaled(raw[3].1, scale_fx),
                ),
                (
                    emu_to_px_scaled(raw[2].0, scale_fx),
                    emu_to_px_scaled(raw[2].1, scale_fx),
                ),
            ];
            let kind = kinds
                .iter()
                .find(|(id, _)| *id == shape.id)
                .map_or(PathKind::Rect, |(_, k)| *k);
            SceneNode::Path {
                rect_px: (x, y, w, h),
                quad_px,
                src: *shape,
                kind,
            }
        })
        .collect();
    SceneNode::Group { children }
}

/// Flatten the scene graph into paint order (RN-REQ-17: strict z-order,
/// no reordering) — the raster backend consumes a flat primitive stream;
/// building the tree above and flattening it here (rather than painting
/// while walking) keeps the two concerns separate for when `Group`
/// acquires a real transform/clip.
#[must_use]
pub fn paint_order(node: &SceneNode) -> Vec<&SceneNode> {
    let mut out = Vec::new();
    collect(node, &mut out);
    out
}

fn collect<'a>(node: &'a SceneNode, out: &mut Vec<&'a SceneNode>) {
    match node {
        SceneNode::Group { children } => {
            for child in children {
                collect(child, out);
            }
        }
        path @ SceneNode::Path { .. } => out.push(path),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::affine::{shape_local_transform, Affine2Fx};
    use xenon_layout::scene::{ObjectId, ResolvedShape};

    fn shape(id_key: &str, off: (i64, i64), ext: (i64, i64)) -> ResolvedShape {
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform: Affine2Fx::IDENTITY,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        }
    }

    /// Like [`shape`], but with a genuinely rotated `transform` (App K
    /// B.6, via [`shape_local_transform`]) instead of `Affine2Fx::IDENTITY`
    /// — `rot_60kdeg` here actually drives `transform`, unlike `shape`'s
    /// helper where the field is provenance-only dead weight.
    fn rotated_shape(
        id_key: &str,
        off: (i64, i64),
        ext: (i64, i64),
        rot_60kdeg: i32,
    ) -> ResolvedShape {
        let transform = shape_local_transform(off.0, off.1, ext.0, ext.1, rot_60kdeg, false, false);
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: i64::from(rot_60kdeg),
            flip_h: false,
            flip_v: false,
        }
    }

    #[test]
    fn build_scene_maps_emu_rect_to_device_px() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        let order = paint_order(&scene);
        assert_eq!(order.len(), 1);
        match order[0] {
            SceneNode::Path { rect_px, .. } => assert_eq!(*rect_px, (96, 96, 192, 96)),
            SceneNode::Group { .. } => panic!("expected a Path node"),
        }
    }

    #[test]
    fn build_scene_with_kinds_and_scale_scales_every_coordinate() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
        };
        let scale_1 = build_scene_with_kinds_and_scale(&resolved, &[], SCALE_FX_ONE);
        let scale_1_5 = build_scene_with_kinds_and_scale(&resolved, &[], 98_304); // 1.5
        let rect_px = |scene: &SceneNode| match paint_order(scene)[0] {
            SceneNode::Path { rect_px, .. } => *rect_px,
            SceneNode::Group { .. } => unreachable!(),
        };
        assert_eq!(rect_px(&scale_1), (96, 96, 192, 96), "scale 1.0 baseline");
        assert_eq!(
            rect_px(&scale_1_5),
            (144, 144, 288, 144),
            "scale 1.5 must scale every coordinate by exactly 1.5x"
        );
    }

    #[test]
    fn paint_order_preserves_document_order() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (0, 0), (100, 100)),
                shape("a#2", (200, 200), (100, 100)),
            ],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        let order = paint_order(&scene);
        let ids: Vec<ObjectId> = order
            .iter()
            .map(|n| match n {
                SceneNode::Path { src, .. } => src.id,
                SceneNode::Group { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(
            ids,
            vec![ObjectId::from_key("a#1"), ObjectId::from_key("a#2")]
        );
    }

    #[test]
    fn build_scene_defaults_every_shape_to_rect_kind() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (0, 0), (100, 100))],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        match &paint_order(&scene)[0] {
            SceneNode::Path { kind, .. } => assert_eq!(*kind, PathKind::Rect),
            SceneNode::Group { .. } => unreachable!(),
        }
    }

    #[test]
    fn build_scene_with_kinds_assigns_matching_shapes_and_defaults_the_rest() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (0, 0), (100, 100)),
                shape("a#2", (200, 200), (100, 100)),
            ],
            notes: vec![],
        };
        let kinds = [(ObjectId::from_key("a#1"), PathKind::Ellipse)];
        let scene = build_scene_with_kinds(&resolved, &kinds);
        let order = paint_order(&scene);
        let got: Vec<PathKind> = order
            .iter()
            .map(|n| match n {
                SceneNode::Path { kind, .. } => *kind,
                SceneNode::Group { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(got, vec![PathKind::Ellipse, PathKind::Rect]);
    }

    /// RN-REQ-16: a rotated shape's `quad_px` must be the true (slanted)
    /// device-space quadrilateral, not just `rect_px`'s four AABB corners
    /// relisted. Proven the same way the rest of this project proves
    /// geometry claims — a concrete divergence, not an exact hand-derived
    /// trig oracle (this module has no business re-deriving
    /// `xenon-layout`'s own sin/cos table).
    #[test]
    fn build_scene_with_kinds_computes_true_rotated_quad_diverging_from_aabb() {
        let shape = rotated_shape(
            "a#1",
            (1_905_000, 1_905_000),
            (1_905_000, 952_500),
            1_800_000, // 30 degrees, in 1/60000ths
        );
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape],
            notes: vec![],
        };
        let scene = build_scene_with_kinds(&resolved, &[]);
        let order = paint_order(&scene);
        let (rect_px, quad_px) = match order[0] {
            SceneNode::Path {
                rect_px, quad_px, ..
            } => (*rect_px, *quad_px),
            SceneNode::Group { .. } => unreachable!(),
        };
        let (x, y, w, h) = rect_px;
        let aabb_corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        assert!(
            quad_px.iter().any(|c| !aabb_corners.contains(c)),
            "a rotated shape's true quad must diverge from its bounding box's own \
             corners: quad_px = {quad_px:?}, aabb corners = {aabb_corners:?}"
        );
    }
}
