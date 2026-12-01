//! The run-list path: appending, inserting and deleting runs.

use super::part::{csld_typed_items, shape_or_subtree_contains};
use super::raw::{merged_content, raw_typed, wrap_element};
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, Paragraph, ShapeNode, ShapeTree, TextBody};
use xenon_xml::emit::{Anchor, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawTree, Span};
use xenon_xml::text::escape_text;

/// One paragraph-level, run-LIST-structural edit -- insert a fresh run at
/// a splice position, or exclude an existing run from the rebuilt list
/// entirely. See this module's own top-of-file doc comment ("This
/// module's own run-list-structural path") for why this is deliberately
/// its own small enum, threaded by reference through its own wholly
/// parallel descent, rather than two more [`EditKind`](super::edit_kind::EditKind) variants. Neither
/// variant here ever recurses into an EXISTING run's own content the way
/// [`RunEdit::Style`](super::edits_text::RunEdit::Style)/[`RunEdit::Text`](super::edits_text::RunEdit::Text) always do via `emit_run` --
/// [`RunOp::Insert`] has no existing run to recurse into at all (its own
/// `run_bytes` are already-complete, already-escaped source with no
/// [`crate::tree::Run`] model object behind them --
/// [`synthesize_new_run_xml`]'s own doc comment); [`RunOp::Delete`]'s
/// whole point is that its target run's own bytes are never read, only
/// its ABSENCE from the rebuilt list.
#[derive(Debug, Clone)]
pub enum RunOp {
    /// Splice `run_bytes` in at `at_run_index` among the paragraph's own
    /// runs, `0..=runs.len()` splice semantics (already validated by
    /// [`crate::edit::insert_run_and_reserialize`] before this variant is
    /// ever constructed).
    Insert {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// Splice position among the paragraph's own runs.
        at_run_index: u32,
        /// The new run's own complete, already-escaped source bytes
        /// (`<a:r><a:rPr/><a:t>...</a:t></a:r>`, [`synthesize_new_run_xml`]).
        run_bytes: Vec<u8>,
    },
    /// Exclude the run at `run_index` from the rebuilt list entirely,
    /// `0..runs.len()` (already validated by
    /// [`crate::edit::delete_run_and_reserialize`] before this variant is
    /// ever constructed).
    /// Replace the run at `run_index` with two: `left_bytes` in its place
    /// and `right_bytes` straight after it. Both are the original run
    /// re-emitted with part of its text ([`clone_run_with_text`](super::text::clone_run_with_text)), so they
    /// carry its `a:rPr` and everything else it held, byte for byte.
    Split {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The run's index within that paragraph.
        run_index: u32,
        /// The run with the text before the split point.
        left_bytes: Vec<u8>,
        /// The run with the text from the split point on.
        right_bytes: Vec<u8>,
    },
    Delete {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The run's index within that paragraph.
        run_index: u32,
    },
}

impl RunOp {
    /// The target paragraph's index within the shape's `p:txBody` --
    /// common to both variants, read once by [`emit_txbody_run_op`] to
    /// locate the one paragraph this op recurses into.
    fn paragraph_index(&self) -> u32 {
        match self {
            RunOp::Insert {
                paragraph_index, ..
            }
            | RunOp::Split {
                paragraph_index, ..
            }
            | RunOp::Delete {
                paragraph_index, ..
            } => *paragraph_index,
        }
    }
}

/// Append `run_bytes` after every existing run in `para` -- the one
/// splice position [`emit_paragraph_run_op`]'s own generic branch cannot
/// use [`merged_content`]'s ordinary anchor merge for directly, and so
/// bypasses it -- see this module's own top-of-file doc comment
/// ("Insertion needs one narrow, real fix") for the full "why the generic
/// merge cannot place it" reasoning, mirroring [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own
/// established bypass for the structurally symmetric problem one level up
/// (a freshly-inserted `a:xfrm` needing to land BEFORE `p:spPr`'s own
/// `AtStart` bag content, that function's own doc comment).
///
/// Every bag entry anchored to the paragraph's own PRIOR trailing edge --
/// [`Anchor::AfterTyped`] whichever of the last run's or `a:pPr`'s own
/// captured ordinal is highest, or [`Anchor::AtStart`]/[`Anchor::AtEnd`]
/// when the paragraph had no typed children at all before this insert --
/// is pulled OUT of the bag handed to [`merged_content`] and instead
/// appended, byte-for-byte, in its own original recorded relative order,
/// AFTER `run_bytes`. Every OTHER bag entry (anchored to some EARLIER
/// typed sibling; realistically none, since ECMA's own `CT_TextParagraph`
/// sequence (`pPr?, (br|fld|r)*, endParaRPr?`) admits nothing else
/// between two runs or between `a:pPr` and the first run, but handled
/// generally rather than assumed) still merges through [`merged_content`]
/// exactly as before, untouched.
fn emit_paragraph_with_appended_run(
    tree: &RawTree,
    para: &Paragraph,
    run_bytes: &[u8],
) -> Option<Vec<u8>> {
    let tail_ordinal = para
        .runs
        .last()
        .map(|r| r.at.ordinal)
        .or_else(|| para.props.as_ref().map(|p| p.at.ordinal));

    let mut retained = UnknownBag::new();
    let mut trailing: Vec<u8> = Vec::new();
    for entry in para.unknown.entries() {
        let is_trailing = match (entry.anchor, tail_ordinal) {
            (Anchor::AfterTyped(k), Some(t)) => k == t,
            (Anchor::AtStart, None) => true,
            (Anchor::AtEnd, _) => true,
            _ => false,
        };
        if is_trailing {
            trailing.extend_from_slice(&entry.bytes);
        } else {
            retained.push(entry.anchor, entry.bytes.clone());
        }
    }

    let mut items = Vec::with_capacity(para.runs.len() + 2);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    items.push(RawTypedChild {
        ordinal: None,
        bytes: run_bytes.to_vec(),
    });

    let mut content = merged_content(&items, &retained);
    content.extend_from_slice(&trailing);

    Some(wrap_element(tree, para.at.node, &content))
}

/// `a:p`, run-list-structural leaf: [`RunOp::Insert`] splices a fresh run
/// in at a position (bypassing the generic merge via
/// [`emit_paragraph_with_appended_run`] for the one splice position that
/// needs it, `at_run_index == para.runs.len()`); [`RunOp::Delete`]
/// excludes an existing run entirely, relying on
/// [`xenon_xml::emit::emit_children`]'s own anchor-degradation rule
/// unaided (this module's own top-of-file doc comment: "Deletion needs no
/// special-casing"). `None` when `op`'s own position/index does not
/// resolve against `para.runs` (an out-of-range splice position for
/// `Insert`, or an out-of-range index for `Delete`) -- a caller-invariant
/// safety net in practice ([`crate::edit::insert_run_and_reserialize`]/
/// [`crate::edit::delete_run_and_reserialize`] both validate this same
/// bound before ever constructing `op`), not an expected path, the same
/// REL-REQ-5 "total, not panicking" posture every other leaf in this
/// module already takes.
fn emit_paragraph_run_op(tree: &RawTree, para: &Paragraph, op: &RunOp) -> Option<Vec<u8>> {
    match op {
        RunOp::Split {
            run_index,
            left_bytes,
            right_bytes,
            ..
        } => {
            let run_index = *run_index as usize;
            if run_index >= para.runs.len() {
                return None;
            }
            let mut items = Vec::with_capacity(para.runs.len() + 2);
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx == run_index {
                    // The first half keeps the original's place in the
                    // paragraph; the second is new and follows it directly.
                    items.push(RawTypedChild {
                        ordinal: Some(run.at.ordinal),
                        bytes: left_bytes.clone(),
                    });
                    items.push(RawTypedChild {
                        ordinal: None,
                        bytes: right_bytes.clone(),
                    });
                } else {
                    items.push(raw_typed(tree, run.at));
                }
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
        RunOp::Delete { run_index, .. } => {
            let run_index = *run_index as usize;
            if run_index >= para.runs.len() {
                return None;
            }
            let mut items = Vec::with_capacity(para.runs.len());
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx != run_index {
                    items.push(raw_typed(tree, run.at));
                }
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
        RunOp::Insert {
            at_run_index,
            run_bytes,
            ..
        } => {
            let at_run_index = *at_run_index as usize;
            if at_run_index > para.runs.len() {
                return None;
            }
            if at_run_index == para.runs.len() {
                return emit_paragraph_with_appended_run(tree, para, run_bytes);
            }
            let mut items = Vec::with_capacity(para.runs.len() + 2);
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx == at_run_index {
                    items.push(RawTypedChild {
                        ordinal: None,
                        bytes: run_bytes.clone(),
                    });
                }
                items.push(raw_typed(tree, run.at));
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
    }
}

/// `p:txBody`, run-list-structural leaf's own parent: locates the one
/// paragraph `op.paragraph_index()` names and recurses into it via
/// [`emit_paragraph_run_op`]; every other paragraph, and `a:bodyPr` when
/// present, wrapped verbatim -- mirrors [`emit_txbody`](super::text::emit_txbody)'s own exact
/// structure one level up.
fn emit_txbody_run_op(tree: &RawTree, body: &TextBody, op: &RunOp) -> Option<Vec<u8>> {
    let paragraph_index = op.paragraph_index();
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph_run_op(tree, para, op)?;
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp` / `p:cxnSp` (mirrors `emit_shape`'s own extraction one level
/// up): `p:spPr` verbatim, `p:txBody` recursed via [`emit_txbody_run_op`].
/// `None` for every other [`ShapeNode`] variant -- a `p:pic`/`p:grpSp`/
/// `p:graphicFrame` has no `p:txBody`, so no paragraph/run identity can
/// resolve inside one, the same scope `emit_shape` already establishes
/// for a run-level edit.
fn emit_shape_run_op(tree: &RawTree, node: &ShapeNode, op: &RunOp) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_run_op(tree, body, op)?;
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

/// `p:grpSp`, run-list-structural path -- mirrors `emit_group`'s own
/// exact structure (including reusing [`shape_or_subtree_contains`]
/// unchanged), genuinely recursive through nested groups exactly as
/// `emit_group`'s own doc comment already establishes for its own edit
/// kinds.
fn emit_group_run_op(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: &RunOp,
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
                ShapeNode::Group(nested) => emit_group_run_op(tree, nested, shape_id, op)?,
                _ => emit_shape_run_op(tree, child, op)?,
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

/// `p:spTree`, run-list-structural path -- mirrors `emit_sp_tree`'s own
/// exact structure (including reusing [`shape_or_subtree_contains`]
/// unchanged) one level up from [`emit_group_run_op`], the same
/// group-aware reach `emit_sp_tree`'s own doc comment already
/// establishes for its own edit kinds.
fn emit_sp_tree_run_op(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: &RunOp,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => emit_group_run_op(tree, group, shape_id, op)?,
                _ => emit_shape_run_op(tree, node, op)?,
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

/// The run-list-structural path's own top-level entry point -- the same
/// 3-level `p:spTree` -> `p:cSld` -> root `p:sld` wrap-up
/// [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape) already
/// establish, calling [`emit_sp_tree_run_op`] at the bottom. `lifted`
/// must be the [`LiftedPart`] `lift_part` produced from `tree` itself,
/// same caller contract every sibling top-level entry point in this
/// module already states. `None` when `shape_id` does not resolve
/// anywhere in `lifted.tree`, or `op`'s own paragraph/run identity does
/// not resolve inside the shape once found -- see
/// [`emit_paragraph_run_op`]'s own doc comment for why this is a
/// caller-invariant safety net in practice.
pub fn emit_part_with_run_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: &RunOp,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_run_op(tree, &lifted.tree, shape_id, op)?;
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

/// **Every run this module synthesizes carries an empty `<a:rPr/>`**, and
/// that is load-bearing rather than cosmetic. `xenon_model::edit`'s
/// run-level mutate primitives require an `a:rPr` to write into
/// (`EditError::RunHasNoProperties`), so a run emitted without one could
/// have its text rewritten but could never be styled or given a
/// hyperlink -- text this engine created was, in practice, text this
/// engine could not format. An empty `a:rPr` is schema-legal
/// (`CT_TextCharacterProperties` has no required attribute or child) and
/// carries no direct formatting, so it means exactly what its absence
/// meant: inherit everything. The difference is that it can now be
/// edited.
///
/// Hand-synthesizes one brand-new `<a:r><a:rPr/><a:t>...</a:t></a:r>`'s complete
/// byte sequence -- [`crate::edit::insert_run_and_reserialize`]'s own
/// fresh content, with no source span to slice (same "genuinely new
/// bytes" posture [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own doc comment already
/// establishes one level up, for a whole shape rather than one run). No
/// `a:rPr` at all (ECMA `CT_RegularTextRun` makes it `minOccurs="0"` --
/// the task's own stated shape for this primitive, matching how
/// [`crate::edit::set_run_text_and_reserialize`]'s own [`RunEdit::Text`](super::edits_text::RunEdit::Text)/
/// [`TextEdit::Inserted`](super::edits_text::TextEdit::Inserted) arm already synthesizes a bare `<a:t>...</a:t>`
/// with no properties assumed either). `text` is escaped via
/// [`escape_text`] -- the identical TEXT-CONTENT escape rules
/// `emit_run`'s own [`RunEdit::Text`](super::edits_text::RunEdit::Text) arm already uses for the same
/// concern; always the expanded `<a:t>...</a:t>` form, even for empty
/// text, matching [`TextEdit::Inserted`](super::edits_text::TextEdit::Inserted)'s own established convention
/// rather than a self-closing `<a:t/>` shortcut.
///
/// Not checked here for XML-illegal control characters --
/// [`crate::edit::insert_run_and_reserialize`]'s own pre-flight
/// validation (`crate::edit::contains_illegal_xml_char`) already
/// rejects those before this function is ever reached, the same "reject
/// before writing anything" division of labor
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own doc comment already establishes for
/// its own `text`/`name` fields.
pub(crate) fn synthesize_new_run_xml(text: &str) -> Vec<u8> {
    let escaped = escape_text(text);
    let mut out = Vec::with_capacity(escaped.len() + "<a:r><a:rPr/><a:t></a:t></a:r>".len());
    out.extend_from_slice(b"<a:r><a:rPr/><a:t>");
    out.extend_from_slice(escaped.as_bytes());
    out.extend_from_slice(b"</a:t></a:r>");
    out
}
