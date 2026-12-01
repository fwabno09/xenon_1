//! The reorder path: a shape moved in z-order.

use super::part::{csld_typed_items, shape_or_subtree_contains};
use super::raw::{merged_content, raw_typed, wrap_element};
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, ShapeNode, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};

/// Every child in `children`, wrapped 100% verbatim ([`raw_typed`]), in
/// the model's own CURRENT array/iteration order -- this whole reorder
/// path's one real emit-level insight, stated in full in this module's
/// own top-of-file doc comment (the "first REORDER path" paragraph):
/// output order is array order, never `ordinal`, so simply mapping
/// `children` in its own (already reordered, by the time this module is
/// ever called -- `crate::edit::reorder_shape_in_place`) order
/// reproduces that reorder exactly. Deliberately the ONE place in this
/// module that builds a `Vec<RawTypedChild>` and does **not** sort it by
/// ordinal afterward -- see this module's own doc comment for why
/// sorting here would be a bug, not a harmless no-op.
fn raw_typed_list(tree: &RawTree, children: &[ShapeNode]) -> Vec<RawTypedChild> {
    children
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect()
}

/// `p:spTree`, reorder path (mirrors `emit_sp_tree`'s own descent shape
/// -- see this module's own top-of-file doc comment for how the leaf
/// differs). `shape_id` directly among the top-level shapes means THIS
/// level is the one `crate::edit::reorder_shape_in_place` already
/// reordered: every top-level child, [`raw_typed_list`]'s verbatim
/// treatment, in the model's current order -- full stop, no recursion.
/// Otherwise, exactly one top-level [`ShapeNode::Group`] contains
/// `shape_id` somewhere inside it ([`shape_or_subtree_contains`]); this
/// level's own order is untouched by a reorder happening deeper inside
/// that one child's own subtree, so every OTHER top-level child is
/// wrapped verbatim in its own unchanged position, and the one
/// containing group recurses via [`emit_group_reordered`].
///
/// `None` when `shape_id` is not found anywhere -- a caller-invariant
/// violation in practice
/// ([`crate::edit::reorder_shape_z_order_and_reserialize`] already
/// confirmed this same identity resolves during its own mutation step,
/// immediately before ever calling this function), but this stays total
/// rather than panicking (REL-REQ-5), the same posture
/// [`emit_edited_part`](super::part::emit_edited_part)'s own doc comment already documents for its
/// analogous internal-consistency case.
fn emit_sp_tree_reordered(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    if shape_tree.shapes.iter().any(|n| n.id() == shape_id) {
        let items = raw_typed_list(tree, &shape_tree.shapes);
        return Some(wrap_element(
            tree,
            shape_tree.at.node,
            &merged_content(&items, &shape_tree.unknown),
        ));
    }

    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let ShapeNode::Group(group) = node else {
                // shape_or_subtree_contains only ever recurses through a
                // Group to find a non-direct match (its own doc comment);
                // a non-Group node satisfying it must therefore have
                // matched by direct id, which the `any` check above
                // already would have caught. Unreachable, but total
                // rather than panicking (REL-REQ-5).
                return None;
            };
            let bytes = emit_group_reordered(tree, group, shape_id)?;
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

/// `p:grpSp`, reorder path -- the exact same two-way shape
/// [`emit_sp_tree_reordered`] takes one level up, applied to one group's
/// own `children` instead of the part's top-level `shapes` (mirrors
/// `emit_group`'s own descent one level down, same leaf difference).
/// `p:grpSpPr`, when present, is always wrapped verbatim FIRST regardless
/// of which branch below fires -- a group's own transform is never
/// itself a reorder TARGET on this path (only something shapes are
/// reordered THROUGH, [`crate::edit::ZOrderMove`]'s own scope), and
/// ECMA's own `CT_GroupShape` fixes it as the first child of any
/// `p:grpSp` (`p:nvGrpSpPr, p:grpSpPr, EG_ObjectChoices*`) -- pushing it
/// first into `items`, unconditionally, before any child, reproduces
/// that schema order directly from ARRAY position (this module's own doc
/// comment: output order is array order), the same "control placement by
/// push order, don't rely on sorting-by-ordinal to fix it up afterward"
/// discipline this whole reorder path follows throughout.
fn emit_group_reordered(tree: &RawTree, group: &GroupShape, shape_id: ObjectId) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }

    if group.children.iter().any(|n| n.id() == shape_id) {
        items.extend(raw_typed_list(tree, &group.children));
        return Some(wrap_element(
            tree,
            group.at.node,
            &merged_content(&items, &group.unknown),
        ));
    }

    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let ShapeNode::Group(nested) = child else {
                // Same unreachable-but-total reasoning as
                // emit_sp_tree_reordered's own doc comment.
                return None;
            };
            let bytes = emit_group_reordered(tree, nested, shape_id)?;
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

/// The reorder path's own top-level entry point -- the third sibling of
/// [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape) this module's
/// own top-of-file doc comment promises: the SAME 3-level wrap-up
/// (`p:spTree` -> `p:cSld` -> the root `p:sld` element), calling
/// [`emit_sp_tree_reordered`] at the bottom instead of `emit_sp_tree`/
/// `emit_sp_tree_with_appended_shape`. Prolog/epilog (the XML
/// declaration and anything else outside the root element) preserved
/// identically to both siblings -- see [`emit_edited_part`](super::part::emit_edited_part)'s own doc
/// comment for the full SPEC-03 IO-REQ-7 citation, applied here
/// unchanged, not re-derived.
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, its own `tree.shapes` (or some nested group's own `children`)
/// already reordered in place by `crate::edit::reorder_shape_in_place`
/// -- same caller contract [`emit_edited_part`](super::part::emit_edited_part)/
/// [`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape) already state for their own
/// `lifted` parameter, extended here to also require the reorder
/// mutation specifically (mismatched or unreordered input produces bytes
/// that don't reflect the intended change, not a crash -- there is
/// nothing in `tree`/`lifted`'s own shape for this function to detect
/// that invariant violation by).
///
/// `None` when `shape_id` does not resolve anywhere in `lifted.tree` --
/// see [`emit_sp_tree_reordered`]'s own doc comment for why this is a
/// caller-invariant safety net in practice, not an expected path.
pub fn emit_part_with_reordered_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_reordered(tree, &lifted.tree, shape_id)?;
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
