//! The paragraph-lifecycle path: inserting and deleting paragraphs.

use super::part::{csld_typed_items, shape_or_subtree_contains};
use super::raw::{merged_content, raw_typed, wrap_element};
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, ShapeNode, ShapeTree, TextBody};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};
use xenon_xml::text::escape_text;

/// One paragraph-lifecycle operation on a target shape's own `p:txBody` --
/// [`crate::edit::insert_paragraph_and_reserialize`]'s fresh splice or
/// [`crate::edit::delete_paragraph_and_reserialize`]'s removal. See this
/// module's own top-of-file "PARAGRAPH-lifecycle path" doc-comment
/// paragraph for why this is a small, separate, `Copy` enum rather than
/// two more [`EditKind`](super::edit_kind::EditKind) variants reusing `emit_shape`/`emit_group`/
/// `emit_sp_tree` directly.
#[derive(Debug, Clone, Copy)]
pub enum ParagraphOp<'a> {
    /// [`crate::edit::insert_paragraph_and_reserialize`]'s own edit:
    /// splice `new_paragraph_bytes` (already fully synthesized --
    /// [`synthesize_new_paragraph_xml`]) into the target `p:txBody` at
    /// `at_index` (`0..=body.paragraphs.len()`, splice semantics -- see
    /// that function's own doc comment).
    Insert {
        /// Splice position among the target `p:txBody`'s existing
        /// paragraphs; `body.paragraphs.len()` itself is the "append"
        /// case.
        at_index: u32,
        /// The already-synthesized `<a:p>...</a:p>` bytes.
        new_paragraph_bytes: &'a [u8],
    },
    /// [`crate::edit::delete_paragraph_and_reserialize`]'s own edit:
    /// remove the `a:p` at `paragraph_index`.
    Delete {
        /// The paragraph to remove, among the target `p:txBody`'s
        /// existing paragraphs.
        paragraph_index: u32,
    },
}

/// `p:txBody` (the paragraph-lifecycle leaf, mirroring [`emit_txbody`](super::text::emit_txbody)'s
/// own shape one level up): `a:bodyPr` (verbatim, if present) plus every
/// paragraph, either spliced ([`ParagraphOp::Insert`], a fresh paragraph
/// with no source span inserted at the given array position among the
/// existing, all-verbatim paragraphs -- placed correctly by array PUSH
/// ORDER alone, the exact same load-bearing `emit_children` fact
/// `emit_sp_tree_with_appended_shape`'s own doc comment already
/// establishes one level up, from `p:spTree` to `p:txBody`) or filtered
/// ([`ParagraphOp::Delete`], the target paragraph's own [`RawTypedChild`]
/// simply omitted from `items` -- [`xenon_xml::emit::emit_children`]'s own
/// documented anchor-projection rule then re-anchors any bag entry that
/// had been anchored to the deleted paragraph's own ordinal to its
/// nearest surviving predecessor, the B.47 "deletions handled as a
/// projection" case that machinery already supports natively, nothing
/// extra needed here).
///
/// Returns `None` when the requested position/index is out of range for
/// `body.paragraphs` -- `at_index > body.paragraphs.len()` (splice,
/// `0..=len()`) or `paragraph_index >= body.paragraphs.len()` (delete,
/// `0..len()`) -- a defensive re-check mirroring every other emit-side
/// `Option` return in this module (REL-REQ-5): the REAL, reported
/// validation is [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]'s own pre-flight
/// check against this same `body.paragraphs.len()`, before this function
/// is ever reached; a `None` here should never actually fire in practice.
fn emit_txbody_with_paragraph_op(
    tree: &RawTree,
    body: &TextBody,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 2);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    match op {
        ParagraphOp::Insert {
            at_index,
            new_paragraph_bytes,
        } => {
            let at_index = at_index as usize;
            if at_index > body.paragraphs.len() {
                return None;
            }
            for para in &body.paragraphs[..at_index] {
                items.push(raw_typed(tree, para.at));
            }
            items.push(RawTypedChild {
                ordinal: None,
                bytes: new_paragraph_bytes.to_vec(),
            });
            for para in &body.paragraphs[at_index..] {
                items.push(raw_typed(tree, para.at));
            }
        }
        ParagraphOp::Delete { paragraph_index } => {
            let paragraph_index = paragraph_index as usize;
            if paragraph_index >= body.paragraphs.len() {
                return None;
            }
            for (idx, para) in body.paragraphs.iter().enumerate() {
                if idx != paragraph_index {
                    items.push(raw_typed(tree, para.at));
                }
            }
        }
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp`/`p:cxnSp` (mirrors `emit_shape`'s own shape, for the
/// paragraph-lifecycle path -- a separate function rather than one more
/// `emit_shape` match arm, see [`ParagraphOp`]'s own doc comment for
/// why): `p:spPr` verbatim, `p:txBody` recursed via
/// [`emit_txbody_with_paragraph_op`]. `None` when `node` is not a
/// `Shape`/`Connector` (a `p:pic`/`p:grpSp`/`p:graphicFrame` has no
/// `p:txBody`, the same scope every run/paragraph-level entry point in
/// this module already states) or has no `p:txBody` at all -- the
/// [`crate::edit::EditError::ShapeHasNoTextBody`] case, already rejected
/// by [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]'s own pre-flight
/// check before this function is ever reached.
fn paragraph_op_shape(tree: &RawTree, node: &ShapeNode, op: ParagraphOp<'_>) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_with_paragraph_op(tree, body, op)?;
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:grpSp` (mirrors `emit_group`'s own group-aware descent, for the
/// paragraph-lifecycle path -- reuses [`shape_or_subtree_contains`]
/// unchanged; see [`ParagraphOp`]'s own doc comment for why this
/// duplicates `emit_group`'s own small loop body instead of calling it).
fn paragraph_op_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => paragraph_op_group(tree, nested, shape_id, op)?,
                _ => paragraph_op_shape(tree, child, op)?,
            };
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

/// `p:spTree` (mirrors `emit_sp_tree`'s own top-level group-aware
/// descent, for the paragraph-lifecycle path).
fn paragraph_op_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => paragraph_op_group(tree, group, shape_id, op)?,
                _ => paragraph_op_shape(tree, node, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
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

/// The paragraph-lifecycle path's own top-level entry point -- the
/// sibling of [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape) this
/// module's own top-of-file doc comment promises, for
/// [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]. Same 3-level
/// wrap-up (`p:spTree` -> `p:cSld` -> the root `p:sld` element) as
/// [`emit_edited_part`](super::part::emit_edited_part), calling [`paragraph_op_sp_tree`] at the bottom
/// instead of `emit_sp_tree`. Prolog/epilog preserved identically to
/// every sibling entry point in this module -- see [`emit_edited_part`](super::part::emit_edited_part)'s
/// own doc comment for the full SPEC-03 IO-REQ-7 citation, applied here
/// unchanged, not re-derived.
///
/// Returns `None` when `shape_id` does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; not a
/// `Shape`/`Connector` node; has no `p:txBody`; or the requested
/// index/position is out of range for that `p:txBody`'s own paragraphs)
/// -- the same total, no-panic contract [`emit_edited_part`](super::part::emit_edited_part)'s own doc
/// comment already states; callers that already validated this same
/// identity during their own pre-flight check should treat a `None` here
/// as an internal-invariant failure.
pub fn emit_part_with_paragraph_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = paragraph_op_sp_tree(tree, &lifted.tree, shape_id, op)?;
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

/// Hand-synthesizes one brand-new `<a:p>...</a:p>` element's complete
/// byte sequence from scratch for
/// [`crate::edit::insert_paragraph_and_reserialize`] -- the
/// paragraph-level counterpart of [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml) (this
/// module's own top-of-file doc comment: genuinely new bytes, no source
/// span to slice).
///
/// Always exactly `<a:p><a:r><a:rPr/><a:t>{escaped}</a:t></a:r></a:p>` -- no
/// `a:pPr`, no `a:rPr` -- matching [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own
/// minimal `p:txBody` synthesis precedent exactly
/// ([`crate::edit::add_shape_and_reserialize`]'s own "Scope, precisely"
/// section: "no bold/italic/underline/color/size choice... a caller
/// wanting styled text calls set_run_style_and_reserialize... afterward"),
/// the same posture [`crate::edit::insert_paragraph_and_reserialize`]'s
/// own doc comment states for this new primitive.
///
/// `text` is escaped via [`escape_text`] -- the identical text-content
/// escape rules `emit_run`'s own [`RunEdit::Text`](super::edits_text::RunEdit::Text) arm and
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own `<a:t>` synthesis both already use
/// for the identical concern. Not checked here for XML-illegal control
/// characters -- [`crate::edit::insert_paragraph_and_reserialize`]'s own
/// pre-flight validation already rejects those before this function is
/// ever reached, the same "reject before writing anything" division of
/// labor [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own doc comment already
/// establishes.
pub(crate) fn synthesize_new_paragraph_xml(text: &str) -> Vec<u8> {
    let escaped = escape_text(text);
    let mut out =
        Vec::with_capacity("<a:p><a:r><a:rPr/><a:t></a:t></a:r></a:p>".len() + escaped.len());
    out.extend_from_slice(b"<a:p><a:r><a:rPr/><a:t>");
    out.extend_from_slice(escaped.as_bytes());
    out.extend_from_slice(b"</a:t></a:r></a:p>");
    out
}
