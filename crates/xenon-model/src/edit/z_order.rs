//! The z-order edit path: which shape is drawn over which.

use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::z_order_node_path;
use crate::emit::emit_part_with_reordered_shape;
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// Which of one shape's four relative z-order moves
/// [`reorder_shape_z_order_and_reserialize`] performs. ECMA-376 gives
/// z-order no dedicated attribute at all: it is document order within
/// whichever `p:spTree`/`p:grpSp` element directly parents the shape —
/// confirmed against this engine's own render pipeline before writing
/// this type, not assumed: `xenon_layout::scene::resolve_scene`'s own
/// `walk` flattens `ShapeTree::shapes`/`GroupShape::children` in plain
/// array order with no re-sorting step, `xenon_layout::scene::ResolvedScene::shapes`'s
/// own doc comment states the consequence plainly ("every resolved
/// shape, in z-order (document order after flattening)"), and
/// `xenon_raster::render`'s own paint loop
/// (`render_scene_png_core`'s `for node in paint_order(&scene)`) paints
/// that exact sequence in order — so a LATER sibling paints OVER an
/// EARLIER one, the "later paints on top" rule this whole primitive
/// relies on. All four variants are relative moves against the shape's
/// own CURRENT position among its own immediate siblings only — there is
/// no "move to absolute index N" or "move directly above/below shape X"
/// primitive here, matching every real authoring tool's own "send
/// backward / bring forward / send to back / bring to front" menu
/// exactly (never a numeric z-index the user types in).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrderMove {
    /// Swap with the next LATER sibling (paints one step closer to the
    /// top). A documented no-op, not an error, when the shape is already
    /// its parent's LAST child.
    Forward,
    /// Swap with the next EARLIER sibling (paints one step closer to the
    /// bottom). A documented no-op, not an error, when the shape is
    /// already its parent's FIRST child.
    Backward,
    /// Move to the very END of its own parent's children — paints on top
    /// of every sibling in that same list. A no-op when already there.
    ToFront,
    /// Move to the very START of its own parent's children — paints
    /// underneath every sibling in that same list. A no-op when already
    /// there.
    ToBack,
}

/// Recursively locates `shape_id` among `shapes` (searching nested
/// [`ShapeNode::Group`] children at any depth — the same "ids unique
/// within a lifted part" guarantee `find_shape_mut`'s own doc comment
/// already cites, so there is never more than one node this could match)
/// and moves it within its own immediate parent's sibling list per
/// `direction` — **never** into a different list: a shape found nested
/// `k` levels deep only ever reorders among that ONE `p:grpSp`'s own
/// `children`, the "scoped to whichever list the target's own immediate
/// parent is" v1 boundary
/// [`reorder_shape_z_order_and_reserialize`]'s own doc comment states.
///
/// Deliberately generic over every [`ShapeNode`] variant (`Shape`/
/// `Connector`/`Picture`/`Group`/`GraphicFrame` alike, via
/// [`ShapeNode::id`]'s own already-generic match) — see
/// [`reorder_shape_z_order_and_reserialize`]'s own doc comment for why
/// that is a deliberately broader scope than every mutate-path entry
/// point above it in this module, not an oversight.
///
/// Returns `true` once `shape_id` is found and processed anywhere in
/// `shapes` (even when `direction` turned out to be a boundary no-op —
/// "found" and "actually moved" are different questions, see
/// [`apply_z_order_move`]'s own doc comment); `false` when no
/// [`ShapeNode`] anywhere in `shapes`, at any depth, carries this id.
fn reorder_shape_in_place(
    shapes: &mut [ShapeNode],
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> bool {
    if let Some(idx) = shapes.iter().position(|n| n.id() == shape_id) {
        apply_z_order_move(shapes, idx, direction);
        return true;
    }
    for node in shapes.iter_mut() {
        if let ShapeNode::Group(group) = node {
            if reorder_shape_in_place(&mut group.children, shape_id, direction) {
                return true;
            }
        }
    }
    false
}

/// Moves the child at `idx` within `shapes` per `direction`, in place.
/// `idx` must be a valid index into `shapes` — every call site just
/// found it via `position`.
///
/// [`ZOrderMove::Forward`]/[`ZOrderMove::Backward`] swap `idx` with its
/// immediate array neighbor, guarded so a boundary position (already
/// last/first) is silently skipped rather than swapping out of bounds
/// (`[T]::swap` panics on an out-of-range index; there is no clamping
/// variant) — the concrete mechanism behind
/// [`reorder_shape_z_order_and_reserialize`]'s own documented "a no-op,
/// not an error" contract for those two variants.
///
/// [`ZOrderMove::ToFront`]/[`ZOrderMove::ToBack`] rotate the sub-slice
/// from `idx` to the relevant end by one: `shapes[idx..].rotate_left(1)`
/// moves the element at `idx` to the very end of `shapes` while shifting
/// every later sibling one step earlier, preserving their own relative
/// order — exactly "bring to front" (last = paints on top,
/// [`ZOrderMove`]'s own doc comment); `shapes[..=idx].rotate_right(1)` is
/// its mirror for "send to back". Both are already safe, allocation-free
/// no-ops when `idx` is already at the relevant end (`[T]::rotate_left`/
/// `rotate_right` never panic for a shift amount within the slice's own
/// length, which a 1-element sub-slice always satisfies), so neither arm
/// needs its own explicit boundary guard the way `Forward`/`Backward` do.
fn apply_z_order_move(shapes: &mut [ShapeNode], idx: usize, direction: ZOrderMove) {
    match direction {
        ZOrderMove::Forward => {
            if idx + 1 < shapes.len() {
                shapes.swap(idx, idx + 1);
            }
        }
        ZOrderMove::Backward => {
            if idx > 0 {
                shapes.swap(idx, idx - 1);
            }
        }
        ZOrderMove::ToFront => shapes[idx..].rotate_left(1),
        ZOrderMove::ToBack => shapes[..=idx].rotate_right(1),
    }
}

/// **First-slice z-order primitive** — this module's fifth entry point
/// (as of this slice); see the module doc comment's own paragraph for
/// this function for the fuller "changes order, never content" framing.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), then calls [`reorder_shape_in_place`] against the
/// lifted part's own top-level `shapes` list — recursing into nested
/// [`ShapeNode::Group`] children exactly as far as needed to find
/// `shape_id`, at any depth, and reordering it within whichever list
/// (top-level `p:spTree`, or one specific `p:grpSp`'s own `children`) is
/// its own immediate parent, per `direction`.
/// [`EditError::ShapeNotFound`] when no [`ShapeNode`] anywhere in the
/// part's shape tree carries this id. Re-emits the whole part via
/// [`emit_part_with_reordered_shape`] (every child's own bytes reused
/// 100% verbatim — a reorder never touches a single byte belonging to
/// any shape's own content, only which array position each one's
/// already-existing span gets concatenated at) and reassembles the whole
/// package exactly the same way every other entry point in this module
/// does ([`reassemble_with_edited_part`]).
///
/// # Scope, precisely (v1 boundary — stated plainly, matching every other
/// module in this crate's own "narrower than the full addressable
/// surface" posture)
///
/// - **Never crosses a group boundary.** All four [`ZOrderMove`]
///   variants are scoped to whichever single list (top-level `p:spTree`,
///   or one `p:grpSp`'s own `children`) the target shape's own immediate
///   parent already is — [`ZOrderMove::ToFront`] on a shape nested inside
///   a group moves it to the end of THAT GROUP's own children, never out
///   of the group and on top of the whole slide. A caller wanting to
///   move a shape INTO or OUT OF a group (a structural re-parenting, not
///   a same-list reorder) has no primitive for that yet in this crate.
/// - **No absolute-position or relative-to-another-shape move.** Only
///   the four ECMA-authoring-tool-equivalent relative moves
///   ([`ZOrderMove`]'s own doc comment) — never "move to index N" or
///   "move directly above/below shape X".
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth. Forward/Backward at an already-last/first position (and
/// ToFront/ToBack when already there) are documented NO-OPS, not
/// errors — this function still returns `Ok` with a freshly
/// re-serialized (content-identical) part in that case, the same
/// "identity resolved, nothing rejected" posture every successful call
/// carries.
pub fn reorder_shape_z_order_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> Result<Vec<u8>, EditError> {
    reorder_shape_z_order_and_reserialize_recording(pptx_bytes, part_name, shape_id, direction)
        .map(|(bytes, _changeset)| bytes)
}

/// [`reorder_shape_z_order_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **A touch is recorded even when the move is a documented no-op**, and
/// that is a deliberate over-declaration rather than an oversight.
/// [`ZOrderMove::Forward`] against a shape already last in its parent's
/// children succeeds and changes nothing; this still declares the part
/// touched. The alternative — re-walking the tree here to decide whether
/// the position actually moved — would duplicate the emit path's own
/// decision and could disagree with it. Over-declaring is safe for the
/// IO-A4 loss gate in a way under-declaring is not:
/// `xenon_opc::package_loss` uses touches to *explain* a changed part, so
/// a touch on an unchanged part explains nothing and costs nothing, while
/// a missing touch on a changed one is an `E_SERIALIZE`.
///
/// No structural record: the shape moves within one part's own shape tree;
/// no package member is added, removed or renamed.
///
/// # Errors
/// Identical to [`reorder_shape_z_order_and_reserialize`]'s own — this is
/// that function's body.
pub fn reorder_shape_z_order_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    if !reorder_shape_in_place(&mut lifted.tree.shapes, shape_id, direction) {
        return Err(EditError::ShapeNotFound { shape_id });
    }

    let new_part_bytes =
        emit_part_with_reordered_shape(&tree, &lifted, shape_id).ok_or_else(|| {
            EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during mutation but not during re-emit"
                ),
            }
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(z_order_node_path(shape_id, direction)))?;
    Ok((final_bytes, changeset))
}
