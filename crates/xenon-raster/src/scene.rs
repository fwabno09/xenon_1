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
//! here is *literally* the shape's resolved bounding rectangle
//! (`ResolvedShape::device_aabb`, from `xenon-layout::scene`) — a stroked
//! axis-aligned rect outline, never the shape's real `prstGeom`/`custGeom`
//! outline (App K B.9's 187-preset evaluator is its own future ticket,
//! explicitly out of scope here). A slide full of `roundRect`/`ellipse`/
//! `star5` shapes will render as identical plain rectangles. This is
//! useful for verifying geometry placement (position/size/rotation-AABB)
//! end-to-end, not for verifying visual shape fidelity.

use xenon_layout::math::emu_to_px;
use xenon_layout::scene::ResolvedScene;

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
    /// A stroked axis-aligned rectangle outline in device pixels (RN-INV-2
    /// mapping, scale 1.0), `src` correlating back to the model (RN-REQ-3).
    Path {
        /// Device-pixel-space rect: `(x, y, width, height)`, already
        /// `round_emu`-mapped from EMU (no floats until the raster
        /// backend call boundary).
        rect_px: (i64, i64, i64, i64),
        /// The originating shape's identity (RN-REQ-3 diagnostics
        /// correlation).
        src: xenon_layout::scene::ResolvedShape,
    },
}

/// Build the retained scene graph from a resolved slide (RN-INV-2: the
/// EMU-to-pixel mapping is applied exactly once, here, at drawable
/// construction — `px = round_emu(emu, 9525)` at the default 96 DPI,
/// render-scale `k` hardcoded to 1.0 for this slice, App K B.10).
#[must_use]
pub fn build_scene(resolved: &ResolvedScene) -> SceneNode {
    let children = resolved
        .shapes
        .iter()
        .map(|shape| {
            let (min_x, min_y, max_x, max_y) = shape.device_aabb();
            let x = emu_to_px(min_x);
            let y = emu_to_px(min_y);
            let w = emu_to_px(max_x) - x;
            let h = emu_to_px(max_y) - y;
            SceneNode::Path {
                rect_px: (x, y, w, h),
                src: *shape,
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
    use xenon_layout::affine::Affine2Fx;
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
}
