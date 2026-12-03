//! Aligning and distributing shapes.

use super::view_shape::{
    shape_find_rel_target, shape_try_lift_named_part, SHAPE_SLIDE_LAYOUT_REL_SUFFIX,
    SHAPE_SLIDE_MASTER_REL_SUFFIX,
};
use super::Engine;
use crate::error::{map_edit_error, XnCode, XnError};
use xenon_layout::scene::resolve_scene_with_chain;
use xenon_model::edit::{set_shape_transform_and_reserialize_recording, ShapeTransformEdit};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;

/// A box as it lies on the slide, from its four resolved corners (top-left,
/// top-right, bottom-left, bottom-right): where it would be unturned about
/// its own centre, and how far it is turned -- every group it is in
/// included. A mirrored box is read along its top edge as it is seen, which
/// is the way its text runs.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub(super) fn upright_box([tl, tr, bl, br]: [(i64, i64); 4]) -> (i64, i64, i64, i64, i64) {
    let side = |a: (i64, i64), b: (i64, i64)| ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (across, down) = (side(tl, tr), side(tl, bl));
    let (w, h) = (across.0.hypot(across.1), down.0.hypot(down.1));
    let mirrored = across.0 * down.1 - across.1 * down.0 < 0.0;
    let along = if mirrored { side(tr, tl) } else { across };
    let turn = (along.1.atan2(along.0).to_degrees() * 60_000.0).round() as i64;
    let (cx, cy) = ((tl.0 + br.0) as f64 / 2.0, (tl.1 + br.1) as f64 / 2.0);
    (
        (cx - w / 2.0).round() as i64,
        (cy - h / 2.0).round() as i64,
        w.round() as i64,
        h.round() as i64,
        turn.rem_euclid(21_600_000),
    )
}

impl Engine {
    /// `align_shapes` / `distribute_shapes`: move several top-level shapes
    /// on one slide together.
    ///
    /// **Measured the way PowerPoint measures**, which is not the same way
    /// for both commands (found by running PowerPoint's own Align and
    /// Distribute on the same deck and comparing every position):
    ///
    /// - ALIGN uses the axis-aligned box around what is DRAWN, so a
    ///   rotated shape lines up by its visible corners -- against the
    ///   targets' combined box, or the slide.
    /// - DISTRIBUTE uses each shape's OWN, unrotated box: PowerPoint left a
    ///   45-degree square where it was in a row whose unrotated boxes were
    ///   already evenly spaced. Gaps are equal between the two outermost
    ///   shapes, which stay put, or across the slide with both margins
    ///   counted as gaps.
    ///
    /// Positions agree with PowerPoint's to within 1 EMU (its own values
    /// are whole hundredths of a point).
    ///
    /// Moving only ever changes `a:off`. A placeholder that inherits its
    /// position from the layout is given a transform of its own, with the
    /// size (and any rotation) it already showed, so it keeps its shape.
    ///
    /// **Top-level objects only** -- shapes, connectors, groups, pictures,
    /// tables and charts. A shape inside a group is positioned in the
    /// group's own coordinates, and is refused rather than half-handled.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for a target this cannot move, as above.
    pub(crate) fn arrange_shapes(
        &mut self,
        part_name: &str,
        ids: &[ObjectId],
        op: crate::transaction::ArrangeOp,
        to_slide: bool,
    ) -> Result<(), XnError> {
        use crate::transaction::{AlignEdge, ArrangeOp};
        let stage = op.name();
        let refuse = |why: String| {
            XnError::new(
                XnCode::MutationRejected,
                stage,
                format!("E_MUTATION_REJECTED: {why}"),
            )
        };
        let raw = self
            .package
            .part(part_name)
            .and_then(|p| p.xml(&self.xml_limits).ok())
            .ok_or_else(|| refuse(format!("{part_name} could not be read")))?;
        let mut diags = Vec::new();
        let lifted = lift_part(raw, part_name, &mut diags)
            .ok()
            .flatten()
            .ok_or_else(|| refuse(format!("{part_name} has no shapes")))?;
        let layout_name =
            shape_find_rel_target(&self.package, part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
        let layout_tree = layout_name
            .as_deref()
            .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
        let master_tree = layout_name
            .as_deref()
            .and_then(|ln| shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX))
            .and_then(|n| shape_try_lift_named_part(&self.package, &n, &self.xml_limits));
        let (slide_w, slide_h) = self.slide_size_emu();
        let scene = resolve_scene_with_chain(
            &lifted.tree,
            layout_tree.as_ref(),
            master_tree.as_ref(),
            slide_w,
            slide_h,
        );

        // Each target: its own transform (or the inherited one), and the
        // box around what is drawn, (min_x, min_y, max_x, max_y).
        struct Item {
            id: ObjectId,
            own: bool,
            off: (i64, i64),
            ext: (i64, i64),
            rot: i64,
            bbox: (i64, i64, i64, i64),
            /// The shape's own box, unrotated.
            own_box: (i64, i64, i64, i64),
        }
        let mut items = Vec::with_capacity(ids.len());
        for &id in ids {
            let node = lifted
                .tree
                .shapes
                .iter()
                .find(|n| n.id() == id)
                .ok_or_else(|| {
                    refuse(format!(
                        "shape {} is inside a group; only shapes at the top level of a slide \
                     can be aligned or distributed",
                        id.to_hex()
                    ))
                })?;
            let own = match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                    s.sp_pr.as_ref().and_then(|p| p.xfrm.as_ref()).is_some()
                }
                ShapeNode::Group(g) => g.grp_sp_pr.as_ref().and_then(|p| p.xfrm.as_ref()).is_some(),
                // A picture, a table and a chart are moved like any other
                // shape (`set_shape_transform` reaches all three), so they
                // line up like any other shape. They used to be refused
                // here, from the time they could not be moved at all --
                // which made Align fail on any selection with a picture in
                // it.
                ShapeNode::Picture(p) => p.sp_pr.as_ref().and_then(|p| p.xfrm.as_ref()).is_some(),
                ShapeNode::GraphicFrame(f) => f.xfrm.is_some(),
            };
            let resolved = scene.shapes.iter().find(|r| r.id == id).ok_or_else(|| {
                refuse(format!(
                    "shape {} has no position, of its own or from its layout",
                    id.to_hex()
                ))
            })?;
            items.push(Item {
                id,
                own,
                off: resolved.local_off,
                ext: resolved.local_ext,
                rot: resolved.rot_60kdeg,
                bbox: resolved.device_aabb(),
                own_box: (
                    resolved.local_off.0,
                    resolved.local_off.1,
                    resolved.local_off.0 + resolved.local_ext.0,
                    resolved.local_off.1 + resolved.local_ext.1,
                ),
            });
        }

        // How far each target moves.
        let mut moves: Vec<(i64, i64)> = vec![(0, 0); items.len()];
        let span = |vertical: bool, b: &(i64, i64, i64, i64)| {
            if vertical {
                (b.1, b.3)
            } else {
                (b.0, b.2)
            }
        };
        match op {
            ArrangeOp::Align(edge) => {
                let vertical =
                    matches!(edge, AlignEdge::Top | AlignEdge::Middle | AlignEdge::Bottom);
                let (lo, hi) = if to_slide {
                    (0, if vertical { slide_h } else { slide_w })
                } else {
                    items
                        .iter()
                        .map(|it| span(vertical, &it.bbox))
                        .fold((i64::MAX, i64::MIN), |(lo, hi), (a, b)| {
                            (lo.min(a), hi.max(b))
                        })
                };
                for (it, mv) in items.iter().zip(moves.iter_mut()) {
                    let (a, b) = span(vertical, &it.bbox);
                    let d = match edge {
                        AlignEdge::Left | AlignEdge::Top => lo - a,
                        AlignEdge::Right | AlignEdge::Bottom => hi - b,
                        // Centres compared doubled, and halved with
                        // floor division: truncation toward zero would put
                        // shapes either side of the line half an EMU
                        // apart, depending on the sign of their move.
                        AlignEdge::Center | AlignEdge::Middle => {
                            ((lo + hi) - (a + b)).div_euclid(2)
                        }
                    };
                    *mv = if vertical { (0, d) } else { (d, 0) };
                }
            }
            ArrangeOp::Distribute { vertical } => {
                let mut order: Vec<usize> = (0..items.len()).collect();
                order.sort_by_key(|&i| {
                    let (a, b) = span(vertical, &items[i].own_box);
                    a + b
                });
                let sizes: Vec<i64> = order
                    .iter()
                    .map(|&i| {
                        let (a, b) = span(vertical, &items[i].own_box);
                        b - a
                    })
                    .collect();
                let total: i64 = sizes.iter().sum();
                let n = order.len() as i64;
                let extent = if vertical { slide_h } else { slide_w };
                // Relative to the slide, the margins count as gaps -- unless
                // the shapes are bigger than the slide altogether. Then
                // PowerPoint pins the outermost two to the slide's edges and
                // overlaps the rest evenly, rather than pushing shapes off
                // the slide (measured: four 2.6 in cards on a 7.5 in slide).
                let overflow = to_slide && total > extent && n > 1;
                let (start, end, gaps) = if to_slide && !overflow {
                    (0, extent, n + 1)
                } else if overflow {
                    (0, extent, n - 1)
                } else {
                    let first = span(vertical, &items[order[0]].own_box).0;
                    let last = span(vertical, &items[order[order.len() - 1]].own_box).1;
                    (first, last, n - 1)
                };
                // Exact positions in f64, each rounded on its own, so the
                // rounding never accumulates along the row.
                let gap = (end - start - total) as f64 / gaps as f64;
                let mut pos = start as f64 + if to_slide && !overflow { gap } else { 0.0 };
                for (k, &i) in order.iter().enumerate() {
                    let target = pos.round() as i64;
                    let (a, _) = span(vertical, &items[i].own_box);
                    moves[i] = if vertical {
                        (0, target - a)
                    } else {
                        (target - a, 0)
                    };
                    pos += sizes[k] as f64 + gap;
                }
            }
        }

        let mut bytes = self.current.clone();
        let mut unit = ChangeSet::new();
        let mut changed = false;
        for (it, (dx, dy)) in items.iter().zip(&moves) {
            if *dx == 0 && *dy == 0 && it.own {
                continue;
            }
            let edit = ShapeTransformEdit {
                off: Some((it.off.0 + dx, it.off.1 + dy)),
                ext: (!it.own).then_some(it.ext),
                rot_60kdeg: (!it.own && it.rot != 0).then(|| i32::try_from(it.rot).unwrap_or(0)),
                ..ShapeTransformEdit::default()
            };
            let (next, step) =
                set_shape_transform_and_reserialize_recording(&bytes, part_name, it.id, edit)
                    .map_err(|e| map_edit_error(stage, &e))?;
            bytes = next;
            unit.append(step)
                .map_err(|e| map_edit_error(stage, &xenon_model::edit::EditError::ChangeSet(e)))?;
            changed = true;
        }
        if !changed {
            return Ok(());
        }
        self.adopt_mutation(stage, bytes, unit)
    }
}
