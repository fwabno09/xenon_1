//! Emitting an edited part: shape, group, shape tree and the part around
//! them.

use super::adjust::emit_sp_pr_adjust;
use super::edit_kind::EditKind;
use super::edits_text::RunEdit;
use super::effect::emit_sp_pr_effect;
use super::fill::{emit_sp_pr_fill, emit_sp_pr_geometry};
use super::group::emit_group_child_with_rewritten_xfrm;
use super::line::emit_sp_pr_ln;
use super::para_props::{emit_body_pr, emit_txbody_paragraph_align};
use super::raw::{merged_content, raw_typed, wrap_element};
use super::text::emit_txbody;
use super::xfrm::emit_sp_pr;
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, Shape, ShapeNode, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};

/// `p:spPr` verbatim (if present) plus `p:txBody` recursed via
/// [`emit_txbody`] — the one subtree shape BOTH [`EditKind::RunStyle`] and
/// [`EditKind::RunText`] take (this module's own doc comment: `RunText`
/// shares `RunStyle`'s exact subtree choice), factored out once so
/// [`emit_shape`]'s own two run-level match arms don't duplicate this
/// four-line body a second time — only the [`RunEdit`] each arm builds to
/// pass down differs.
fn emit_shape_run_edit(
    tree: &RawTree,
    shape: &Shape,
    paragraph_index: u32,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody(tree, body, paragraph_index, run_index, run_edit)?;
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

/// `p:sp` / `p:cxnSp` (both [`ShapeNode`] variants wrap [`crate::tree::Shape`]):
/// exactly one of `p:spPr`/`p:txBody` recursed and the other verbatim, per
/// `edit_kind` — both [`EditKind::RunStyle`] and [`EditKind::RunText`]
/// recurse into `p:txBody` (via [`emit_shape_run_edit`]/[`emit_txbody`])
/// and copy `p:spPr` verbatim, unchanged in shape from every version of
/// this module before this slice; only [`EditKind::ShapeTransform`]
/// recurses into `p:spPr` (via [`emit_sp_pr`]) and copies `p:txBody`
/// verbatim instead — no two of this module's three edit kinds ever both
/// recurse in the same call (see [`EditKind`]'s own doc comment). `None`
/// when `node` is not a `Shape`/`Connector` variant at all (a `p:pic`/
/// `p:grpSp`/`p:graphicFrame` has no `p:txBody`, so no run identity can
/// resolve inside one, and this module's own scope excludes all three from
/// the shape-transform path too — see this module's own doc comment) or,
/// for a `RunStyle`/`RunText` edit, has no `p:txBody`.
fn emit_shape(tree: &RawTree, node: &ShapeNode, edit_kind: &EditKind) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        // A picture as the edit target: a transform, and nothing else.
        // Every other `EditKind` addresses text or a fill or line slot a
        // `p:pic` does not carry in the form these edits write, and
        // returning `None` keeps such an edit a hard failure rather than
        // a successful-looking no-op. The rebuild itself is the one
        // ungrouping already uses for a picture child
        // ([`emit_group_child_with_rewritten_xfrm`]): `p:spPr` re-emitted
        // round the new `a:xfrm`, everything else of the `p:pic` --
        // `p:nvPicPr`, `p:blipFill` and its relationship id -- verbatim.
        ShapeNode::Picture(_) => {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            return emit_group_child_with_rewritten_xfrm(tree, node, *xfrm_edit);
        }
        // A graphic frame (a table, a chart, a diagram) likewise takes a
        // transform and nothing else: its `p:xfrm` is rebuilt, the rest of
        // it -- the whole `a:graphic`, the table or the chart reference --
        // passes through verbatim.
        ShapeNode::GraphicFrame(_) => {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            return emit_group_child_with_rewritten_xfrm(tree, node, *xfrm_edit);
        }
        ShapeNode::Group(_) => return None,
    };
    match edit_kind {
        EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
            hlink_edit,
            highlight_edit,
            latin_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            *paragraph_index,
            *run_index,
            RunEdit::Style {
                color_edit: *color_edit,
                hlink_edit: *hlink_edit,
                highlight_edit: *highlight_edit,
                latin_edit: *latin_edit,
            },
        ),
        EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            *paragraph_index,
            *run_index,
            RunEdit::Text {
                text_edit: *text_edit,
            },
        ),
        EditKind::ShapeTransform { xfrm_edit } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, *xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::BodyProps { edit } => {
            // `a:bodyPr` is `p:txBody`'s own first child, so this rebuilds
            // the text body around a freshly-emitted one and leaves every
            // paragraph exactly as authored -- this edit never touches
            // what the text says, only how it sits.
            let body = shape.body.as_ref()?;
            let body_pr = body.body_pr.as_ref()?;
            let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
            items.push(RawTypedChild {
                ordinal: Some(body_pr.at.ordinal),
                bytes: emit_body_pr(tree, body_pr, edit),
            });
            for para in &body.paragraphs {
                items.push(raw_typed(tree, para.at));
            }
            let body_bytes =
                wrap_element(tree, body.at.node, &merged_content(&items, &body.unknown));

            let mut shape_items = Vec::with_capacity(2);
            if let Some(sp_pr) = &shape.sp_pr {
                shape_items.push(raw_typed(tree, sp_pr.at));
            }
            shape_items.push(RawTypedChild {
                ordinal: Some(body.at.ordinal),
                bytes: body_bytes,
            });
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&shape_items, &shape.unknown),
            ))
        }
        EditKind::ShapeFill { write } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_fill(tree, sp_pr.at.node, write.clone())?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeAdjust { edit } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_adjust(tree, sp_pr.at.node, edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        // Not a typed/bag merge at all -- see `emit_shape_identity`.
        EditKind::ShapeGeometry { preset } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_geometry(tree, sp_pr.at.node, preset)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeLine { write, w_touched } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_ln(tree, sp_pr.at.node, *write, *w_touched)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeEffects { shadow, soft_edge } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_effect(tree, sp_pr.at.node, *shadow, *soft_edge)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ParagraphProps {
            paragraph_index,
            edit,
        } => {
            let mut items = Vec::with_capacity(2);
            if let Some(sp_pr) = &shape.sp_pr {
                items.push(raw_typed(tree, sp_pr.at));
            }
            let body = shape.body.as_ref()?;
            let body_bytes = emit_txbody_paragraph_align(tree, body, *paragraph_index, edit)?;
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
    }
}

/// Whether `node` itself IS the shape identified by `shape_id`, OR (for a
/// [`ShapeNode::Group`]) CONTAINS it somewhere in its own subtree, at any
/// depth — the read-only containment predicate both [`emit_sp_tree`] (to
/// decide whether to recurse into a top-level `Group` instead of failing
/// outright) and [`emit_group`] (to decide, among one group's own
/// children, which ONE to recurse into vs. raw-copy verbatim) both need.
/// Every [`ShapeNode`] variant carries a derived id ([`ShapeNode::id`]),
/// so the identity check alone covers `Shape`/`Connector`/`Picture`/
/// `GraphicFrame`/`Group` all matching directly; only `Group` additionally
/// recurses. Id-comparison only, as its own name says — this never
/// inspects or mutates anything about whether a match is actually
/// splice-able (that is [`emit_shape`]/[`emit_group`]'s own concern, via
/// their own `Option` return), and performs no splicing itself.
///
/// `pub(crate)` as of the shape-lifecycle delete/duplicate slice:
/// [`crate::edit::delete_shape_and_reserialize`]'s own locate step reuses
/// this exact predicate (rather than a second, independently-maintained
/// copy) so "does `shape_id` resolve at all, under that primitive's own
/// (all-five-kinds) target rules" is answered by literally the same
/// containment check [`emit_part_with_deleted_shape`](super::shape_delete::emit_part_with_deleted_shape) itself uses to
/// decide where to recurse — the two can never disagree about what
/// "found" means.
pub(crate) fn shape_or_subtree_contains(node: &ShapeNode, shape_id: ObjectId) -> bool {
    if node.id() == shape_id {
        return true;
    }
    match node {
        ShapeNode::Group(group) => group
            .children
            .iter()
            .any(|child| shape_or_subtree_contains(child, shape_id)),
        ShapeNode::Shape(_)
        | ShapeNode::Connector(_)
        | ShapeNode::Picture(_)
        | ShapeNode::GraphicFrame(_) => false,
    }
}

/// `p:grpSp` (mirrors [`emit_sp_tree`]'s own exact structure, one level
/// down, for ONE group's own `children`, as of the slice that closed the
/// "nested inside a `p:grpSp` is out of scope" limitation — this module's
/// own top-of-file doc comment): `p:grpSpPr`, when present, wrapped
/// verbatim via [`raw_typed`] — a group's own transform is never an edit
/// TARGET on this path, only something shapes are reached THROUGH (this
/// module's own doc comment) — plus every child, the ONE child on the edit
/// path recursed and every other child (shape OR group) wrapped verbatim,
/// in original document order.
///
/// "On the edit path" per child, decided by [`shape_or_subtree_contains`]:
/// a direct `Shape`/`Connector` match recurses via [`emit_shape`] (the same
/// leaf every top-level match already used before this slice); another
/// `ShapeNode::Group` that CONTAINS the target somewhere inside itself
/// recurses via **this function again** — genuinely recursive, not a
/// single hardcoded extra level, so a target nested `k` `p:grpSp` levels
/// deep costs exactly `k` nested calls to this function, however large `k`
/// is (ECMA places no limit on group nesting). A `Picture`/`GraphicFrame`
/// child can never itself satisfy [`shape_or_subtree_contains`] (it has no
/// subtree to recurse into, and this task adds no new editable kinds — this
/// module's own doc comment), so it always falls to the verbatim branch.
///
/// `None` when the recursed-into child itself returns `None`
/// ([`emit_shape`]/[`emit_group`]'s own failure cases) or — a
/// caller-invariant violation, never expected in practice, since every real
/// call site only ever reaches this function after
/// [`shape_or_subtree_contains`] already confirmed `shape_id` is somewhere
/// inside `group` one level up — when no child at this level actually
/// contains it after all (REL-REQ-5: total, not panicking, even on an
/// unreachable-in-practice mismatch).
fn emit_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    let mut found = false;
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        // **The group ITSELF as the edit target** (as of the slice that
        // closed the diagnosable-but-not-mutable gap -- see
        // `crate::edit::find_transform_container_mut`'s own doc comment).
        // `p:grpSpPr` is the same `SpPr` type a `p:sp`'s `p:spPr` is, so
        // [`emit_sp_pr`] rebuilds it with no group-specific code path; and
        // [`emit_xfrm`] already preserves `a:chOff`/`a:chExt` verbatim, so
        // the child-coordinate mapping survives a move untouched -- which
        // is what makes moving a group carry its children with it rather
        // than stranding them.
        //
        // Only `ShapeTransform` can target a group. Every other `EditKind`
        // addresses a run, a paragraph, or a fill/line slot `p:grpSpPr`
        // does not have; returning `None` (rather than silently emitting
        // the group verbatim) keeps an unsupported group-targeted edit a
        // hard failure here instead of a successful-looking no-op.
        if group.id == shape_id {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            items.push(RawTypedChild {
                ordinal: Some(grp_sp_pr.at.ordinal),
                bytes: emit_sp_pr(tree, grp_sp_pr, *xfrm_edit)?,
            });
            found = true;
        } else {
            items.push(raw_typed(tree, grp_sp_pr.at));
        }
    }
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => emit_group(tree, nested, shape_id, edit_kind)?,
                _ => emit_shape(tree, child, edit_kind)?,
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

/// `p:spTree`: every top-level shape, the target shape recursed and every
/// other shape verbatim. **As of the slice that closed the "nested inside a
/// `p:grpSp` is out of scope" limitation**: when the target is not directly
/// among the top-level `Shape`/`Connector`/`Picture`/`GraphicFrame` nodes,
/// every top-level [`ShapeNode::Group`] is checked via
/// [`shape_or_subtree_contains`] for whether it CONTAINS the target
/// somewhere inside it; the one that does recurses via [`emit_group`].
/// Every other `ShapeNode` variant besides `Shape`/`Connector`/`Group`
/// still cannot itself be an edit target, at any depth — unchanged from
/// before this slice, this slice only extends REACH through `Group`
/// nodes to find a `Shape`/`Connector` inside one.
fn emit_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => emit_group(tree, group, shape_id, edit_kind)?,
                _ => emit_shape(tree, node, edit_kind)?,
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

/// `p:cSld`'s own TYPED children around a freshly emitted `p:spTree`:
/// the tree itself, and -- when the slide has one -- its `p:bg`,
/// verbatim at its own ordinal.
///
/// **Every emitter that rebuilds `p:cSld` must go through this, and
/// none did.** `p:bg` used to live in [`LiftedPart::csld_unknown`] and
/// came back for free with every merge. When
/// `set_slide_background` needed to rewrite it, it was promoted into
/// its own typed slot, [`LiftedPart::bg`] -- and from that day every
/// OTHER path that rebuilt `p:cSld` from `[p:spTree] + csld_unknown`
/// silently dropped the slide's background. Eight call sites, every
/// shape edit among them: change one word of text on a slide with its
/// own background, and the background was gone, with the op reporting
/// success. It surfaced in a demo deck whose title slide came out white.
///
/// The same hazard this crate's own docs warn about for `a:ln` and the
/// fill choice -- "typing it permanently removes it from the bag,
/// breaking every consumer that relied on the bag" -- one level up, and
/// this time it bit. `a_slide_background_survives_every_kind_of_shape_
/// edit` in `xenon-core` runs one op from each of those paths against a
/// slide that has a background.
pub(super) fn csld_typed_items(
    tree: &RawTree,
    lifted: &LiftedPart,
    sp_tree_bytes: Vec<u8>,
) -> Vec<RawTypedChild> {
    let mut items = Vec::with_capacity(2);
    if let Some(bg) = lifted.bg {
        items.push(raw_typed(tree, bg));
    }
    items.push(RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: sp_tree_bytes,
    });
    // `CT_CommonSlideData` puts `p:bg` first, so ordinal order IS
    // schema order; sorting rather than assuming keeps that true for a
    // document that authored them the other way round.
    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
    items
}

/// Rebuild a whole part's bytes (root start tag through root end tag)
/// around one already-mutated edit target, per this module's own doc
/// comment. `lifted` must be the [`LiftedPart`] `lift_part` produced from
/// `tree` itself (same `RawTree`, mutated in place afterward) — a
/// mismatched pair degrades to `None` rather than emitting bytes that
/// don't actually correspond to `tree`'s spans.
///
/// `edit_kind` says which of this module's three edit kinds this call is
/// performing and carries that kind's own identity/edit-signal fields —
/// see [`EditKind`]'s own doc comment. For [`EditKind::RunStyle`],
/// `color_edit` says whether/how this mutation touched `RunProps::color`
/// (see [`ColorEdit`](super::edits_text::ColorEdit)'s own doc comment); callers get this fact from
/// inspecting the *pre-mutation* `RunProps::color`, not from anything this
/// module recomputes (it only ever sees the already-mutated tree). Any
/// bold/italic/underline change is read straight back out of the
/// already-mutated `RunProps` itself (`build_run_props_start_tag` needs
/// no equivalent out-of-band signal for those three — see that function's
/// own doc comment for why). For [`EditKind::RunText`], `text_edit` says
/// whether `a:t` already existed on the target run before this mutation
/// (see [`TextEdit`](super::edits_text::TextEdit)'s own doc comment); the run's own new text itself
/// needs no separate signal at all — it is read straight back out of the
/// already-mutated [`crate::tree::Run::text`] by `emit_run`, the same
/// "no out-of-band copy" posture `RunStyle`'s own bold/italic/underline
/// fields already take. For [`EditKind::ShapeTransform`], `xfrm_edit`
/// carries the equivalent pre-mutation snapshot for `a:off`/`a:ext`/
/// `a:xfrm` itself — see [`XfrmEdit`](super::edits_shape::XfrmEdit)'s own doc comment.
///
/// Returns `None` when `shape_id` (plus, for a `RunStyle`/`RunText` edit,
/// `paragraph_index`/`run_index`) does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; out of range; not a
/// `Shape`/`Connector` node; or — for a `ShapeTransform` edit — the shape
/// has no `p:spPr`) —
/// a total, no-panic contract (REL-REQ-5); callers that already validated
/// this same identity during mutation should treat a `None` here as an
/// internal-invariant failure.
pub fn emit_edited_part(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree(tree, &lifted.tree, shape_id, edit_kind)?;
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

    // Everything document-level around the root element -- the XML
    // declaration (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`),
    // any PIs/comments/whitespace before it, and (rarely, for a real
    // .pptx part) anything after the root's own end tag -- is tracked by
    // `RawTree::top_level` as siblings of the root, never captured into
    // `LiftedPart` (capture only walks the root ELEMENT's own children,
    // per this module's own doc comment), and so was silently dropped by
    // every earlier version of this function. SPEC-03 IO-REQ-7 (amended
    // v1.7, App K B.5) requires "declaration as read" as part of a dirty
    // part's own canonical form -- this is not an optional nicety.
    // `tree.src()` is the one authority for these bytes; slicing around
    // the root element's own span (not walking `top_level` node-by-node)
    // is simpler and cannot drift from whatever the guard/parser actually
    // accepted, including insignificant top-level whitespace between
    // prolog items that `top_level` itself does not separately track.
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
