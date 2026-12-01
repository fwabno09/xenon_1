//! The delete-shape path.

use super::part::{csld_typed_items, shape_or_subtree_contains};
use super::raw::{merged_content, raw_typed, wrap_element};
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, ShapeNode, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};

/// `p:grpSp` (delete path, mirrors `emit_group`'s own structure one
/// level down): every child of `group` except the ONE being deleted,
/// wrapped verbatim -- OR, for a nested `p:grpSp` that CONTAINS the target
/// somewhere deeper (never itself the target), recursed via this function
/// again, genuinely recursively, the same "`k` nested calls for `k`
/// nesting levels" shape `emit_group`'s own doc comment already
/// establishes for the mutate-in-place paths.
///
/// The target itself, when it is a DIRECT child of `group`, is simply
/// OMITTED from the typed items this function hands to
/// [`merged_content`]/[`emit_children`](xenon_xml::emit::emit_children) -- that function's own anchor-
/// degradation projection (its own doc comment: "an entry anchored to a
/// deleted sibling joins the flush point of the nearest surviving
/// predecessor") already does the rest of the work needed to keep every
/// unknown-bag entry that had anchored against the deleted child's own
/// ordinal correctly placed; this function does not, and need not,
/// duplicate any of that degradation logic itself -- it only has to leave
/// the deleted child's ordinal out of the typed slice it builds.
///
/// **v1 scope boundary, stated plainly** (see
/// [`crate::edit::delete_shape_and_reserialize`]'s own doc comment): when
/// the target is the ONLY child of `group`, the result is a group with an
/// EMPTY `children` list. This function never looks upward to consider
/// deleting the now-empty group itself -- the (now childless) `p:grpSp`
/// is left in place, unconditionally, every time.
///
/// `None` when `shape_id` is not actually found anywhere inside `group`'s
/// own subtree after all -- a caller-invariant violation (every real call
/// site only ever reaches this function after
/// [`shape_or_subtree_contains`] already confirmed `shape_id` is
/// somewhere inside `group` one level up, the same precondition
/// `emit_group`'s own doc comment already states for its own identical
/// `None` case), or when the recursed-into nested group itself returns
/// `None`. Total, not panicking, either way (REL-REQ-5).
fn emit_group_with_deleted_shape(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len());
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            if child.id() == shape_id {
                continue; // The target itself -- omit, do not push.
            }
            let ShapeNode::Group(nested) = child else {
                // shape_or_subtree_contains true AND child.id() !=
                // shape_id only ever happens for a Group whose own
                // subtree contains the target deeper -- every other
                // ShapeNode variant has no subtree to contain anything in
                // (emit_group's own sibling logic above already relies on
                // this identical fact).
                return None;
            };
            let bytes = emit_group_with_deleted_shape(tree, nested, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree` (delete path, mirrors `emit_sp_tree`'s own structure):
/// every top-level shape except the ONE being deleted, wrapped verbatim
/// -- OR, for a top-level `p:grpSp` that CONTAINS the target somewhere
/// inside it, recursed via [`emit_group_with_deleted_shape`]. See that
/// function's own doc comment for the omission mechanism (an emit-time
/// projection over [`emit_children`](xenon_xml::emit::emit_children)'s already-existing anchor-
/// degradation logic, not a new mechanism) and the "leave a now-empty
/// ancestor group in place" v1 scope boundary, both of which apply here
/// unchanged, one level up.
///
/// `None` when `shape_id` does not resolve anywhere in `shape_tree` at
/// all -- [`crate::edit::delete_shape_and_reserialize`]'s own locate step
/// checks this same condition (via the same [`shape_or_subtree_contains`]
/// predicate) before ever reaching this function, so a `None` here is a
/// detected internal inconsistency between that check and this walk,
/// never expected to fire in practice -- REL-REQ-5 total-not-panicking
/// posture, the same division of labor [`emit_edited_part`](super::part::emit_edited_part)'s own doc
/// comment already establishes for its own callers.
fn emit_sp_tree_with_deleted_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            if node.id() == shape_id {
                continue;
            }
            let ShapeNode::Group(group) = node else {
                return None;
            };
            let bytes = emit_group_with_deleted_shape(tree, group, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(node.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, node.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The delete path's own top-level entry point -- the sibling of
/// [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape)/
/// [`emit_part_with_reordered_shape`](super::reorder::emit_part_with_reordered_shape) this module's own top-of-file doc
/// comment and [`crate::edit::delete_shape_and_reserialize`]'s own doc
/// comment both promise: the SAME 3-level wrap-up (`p:spTree` ->
/// `p:cSld` -> the root `p:sld` element) [`emit_edited_part`](super::part::emit_edited_part) already
/// performs, calling [`emit_sp_tree_with_deleted_shape`] at the bottom
/// instead of `emit_sp_tree`.
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant [`emit_edited_part`](super::part::emit_edited_part)'s own doc comment
/// already states. `None` exactly when [`emit_sp_tree_with_deleted_shape`]
/// itself returns `None` -- see that function's own doc comment for when
/// (never expected in practice against a caller that already located
/// `shape_id` first).
pub fn emit_part_with_deleted_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_with_deleted_shape(tree, &lifted.tree, shape_id)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}
