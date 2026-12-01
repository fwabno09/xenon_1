//! Group and ungroup.

use super::edits_shape::XfrmEdit;
use super::part::csld_typed_items;
use super::raw::{merged_content, raw_bytes, raw_typed, wrap_element};
use super::shape_add::escape_attr_value;
use super::text::push_attr;
use super::xfrm::{emit_sp_pr, emit_xfrm};
use crate::object_id::ObjectId;
use crate::tree::{LiftedPart, ShapeNode, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};

/// Shared tail: wrap an already-built `p:spTree` content region up through
/// `p:cSld` to the part's own root element, preserving the part's own XML
/// declaration/prolog/epilog byte-for-byte (SPEC-03 IO-REQ-7's "declaration
/// as read" requirement) -- the exact wrap-up [`emit_edited_part`](super::part::emit_edited_part)/
/// [`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape) each already perform inline; factored
/// out here, additively, once a further two call sites
/// ([`emit_part_with_new_group`]/[`emit_part_with_ungrouped_group`]) needed
/// the identical tail. The pre-existing functions are deliberately left
/// calling their own inline copies rather than rewritten to call this one
/// too -- this task's own discipline is a small, additive, minimal-diff
/// insertion, not a refactor of already-shipped, already-tested code paths
/// nobody asked to touch.
pub(super) fn wrap_part_root(
    tree: &RawTree,
    lifted: &LiftedPart,
    sp_tree_bytes: Vec<u8>,
) -> Vec<u8> {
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

    // Same prolog/epilog XML-declaration preservation as emit_edited_part's
    // own tail -- see that function's own doc comment for the full
    // SPEC-03 IO-REQ-7 citation; applied identically here, not re-derived.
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
    out
}

/// Hand-synthesizes one brand-new `<p:grpSp>...</p:grpSp>` element's
/// complete byte sequence from scratch for
/// [`crate::edit::group_shapes_and_reserialize`] -- the group-level
/// counterpart of [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml) (this module's own doc
/// comment: "genuinely new bytes with no prior source span to slice").
///
/// ECMA-376 `CT_GroupShape`'s own child order (`p:nvGrpSpPr`, `p:grpSpPr`,
/// then `(EG_ShapeGroupElements)*`) is followed exactly: within
/// `p:nvGrpSpPr`, `p:cNvPr`/`p:cNvGrpSpPr`/`p:nvPr`, in that order
/// (`CT_GroupShapeNonVisual`, mirroring `CT_ShapeNonVisual`'s own
/// `p:cNvPr`/`p:cNvSpPr`/`p:nvPr` sequence [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)
/// already follows one level down); within `p:grpSpPr`, a single `a:xfrm`
/// carrying, in ECMA `CT_GroupTransform2D`'s own fixed sequence, `a:off`,
/// `a:ext`, `a:chOff`, `a:chExt` -- `chOff`/`chExt` given the SAME numeric
/// values as `off`/`ext` (this module's own doc comment: the identity-
/// remap convention that keeps every moved child's own untouched `a:off`/
/// `a:ext` resolving to the same absolute position it had before
/// grouping, for ANY positive `ext`, without touching a single child xfrm
/// value). `children_bytes` -- each target's own original element span,
/// already gathered by the caller in original document order
/// ([`emit_sp_tree_with_group`]'s own doc comment) -- are spliced in
/// verbatim after `p:grpSpPr`, in the order given.
fn synthesize_new_group_xml(
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
    children_bytes: &[Vec<u8>],
) -> Vec<u8> {
    let children_len: usize = children_bytes.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(256 + name.len() + children_len);
    out.extend_from_slice(b"<p:grpSp><p:nvGrpSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:chOff");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:chExt");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/></a:xfrm></p:grpSpPr>");
    for child in children_bytes {
        out.extend_from_slice(child);
    }
    out.extend_from_slice(b"</p:grpSp>");
    out
}

/// `p:spTree` (group-creation path): every existing top-level shape NOT
/// among `target_ids` wrapped verbatim in original document order; every
/// shape IN `target_ids` either becomes the anchor point for a freshly-
/// synthesized `p:grpSp` (the FIRST one encountered, in document order --
/// [`crate::edit::group_shapes_and_reserialize`]'s own "at the position of
/// the earliest target" contract) or is omitted entirely (every
/// subsequent one) -- [`emit_children`](xenon_xml::emit::emit_children)'s own documented deletion
/// projection (its own doc comment: "an entry anchored to a deleted
/// sibling joins the flush point of the nearest surviving predecessor")
/// handles any bag content anchored to an omitted target gracefully, for
/// free, the same mechanism [`crate::edit::group_shapes_and_reserialize`]'s
/// own doc comment leans on rather than re-deriving.
///
/// `None` when the number of `target_ids` actually found among
/// `shape_tree.shapes` does not match `target_ids.len()` -- a
/// caller-invariant violation (every id here was already confirmed to
/// resolve to a distinct top-level node during
/// [`crate::edit::group_shapes_and_reserialize`]'s own validation pass),
/// never expected to fire; reported rather than panicked (REL-REQ-5).
#[allow(clippy::too_many_arguments)]
fn emit_sp_tree_with_group(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    target_ids: &[ObjectId],
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Option<Vec<u8>> {
    let mut children_bytes: Vec<Vec<u8>> = Vec::with_capacity(target_ids.len());
    for node in &shape_tree.shapes {
        if target_ids.contains(&node.id()) {
            children_bytes.push(raw_bytes(tree, node.at().node));
        }
    }
    if children_bytes.len() != target_ids.len() {
        return None;
    }
    let new_group_bytes = synthesize_new_group_xml(cnvpr_id, name, off, ext, &children_bytes);

    let mut items: Vec<RawTypedChild> = Vec::with_capacity(shape_tree.shapes.len());
    let mut pending_group = Some(new_group_bytes);
    for node in &shape_tree.shapes {
        let at = node.at();
        if target_ids.contains(&node.id()) {
            if let Some(bytes) = pending_group.take() {
                items.push(RawTypedChild {
                    ordinal: Some(at.ordinal),
                    bytes,
                });
            }
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The group-creation path's own top-level entry point -- mirrors
/// [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape)'s own identical
/// `p:spTree -> p:cSld -> root p:sld` wrap-up ([`wrap_part_root`]).
#[allow(clippy::too_many_arguments)]
pub fn emit_part_with_new_group(
    tree: &RawTree,
    lifted: &LiftedPart,
    target_ids: &[ObjectId],
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_group(tree, &lifted.tree, target_ids, cnvpr_id, name, off, ext)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}

/// Rebuilds one GROUP CHILD's own complete element bytes around a
/// rewritten `a:off`/`a:ext` -- [`crate::edit::ungroup_shapes_and_reserialize`]'s
/// own per-child position rewrite, covering every [`ShapeNode`] variant
/// that can legally sit inside a `p:grpSp` per ECMA's own
/// `EG_ShapeGroupElements` choice group (the same "any kind" reach
/// [`emit_sp_tree_with_group`]'s own doc comment already establishes for
/// the group-CREATION direction, mirrored here for dissolution). Every
/// variant reuses [`emit_sp_pr`]/[`emit_xfrm`] verbatim -- the SAME
/// already-tested splice [`crate::edit::set_shape_transform_and_reserialize`]'s
/// own `EditKind::ShapeTransform` path already exercises through
/// `emit_shape` -- never a second, independently-written xfrm-rewrite
/// mechanism:
///
/// - [`ShapeNode::Shape`]/[`ShapeNode::Connector`]: `p:spPr` recursed via
///   [`emit_sp_pr`], `p:txBody` (if present) wrapped verbatim -- literally
///   `emit_shape`'s own `EditKind::ShapeTransform` arm, inlined here
///   since that function's own signature is keyed to a single `shape_id`
///   this call site has no use for.
/// - [`ShapeNode::Picture`]: `p:spPr` recursed via [`emit_sp_pr`] --
///   simpler than `Shape`, [`crate::tree::Picture`] has no second typed
///   child to preserve alongside it (`image_rel`/`image_link` are mined
///   copies from its own bag, not independently-serialized children -- see
///   that struct's own doc comment).
/// - [`ShapeNode::GraphicFrame`]: its own `p:xfrm` recursed DIRECTLY via
///   [`emit_xfrm`] -- no `p:spPr` wrapper to go through at all
///   ([`crate::tree::GraphicFrame`]'s own doc comment: "unlike every other
///   P0 shape kind, that `p:xfrm` is a direct child, not nested in a
///   `p:spPr`").
/// - [`ShapeNode::Group`] (a nested group, promoted as a passthrough
///   child): `p:grpSpPr` recursed via [`emit_sp_pr`] (the SAME `SpPr`-
///   wrapping-`Xfrm` shape [`crate::tree::Shape`]/[`crate::tree::Picture`]
///   both have), every one of ITS OWN children wrapped verbatim,
///   unchanged -- dissolving the OUTER group never touches an INNER
///   group's own children/`chOff`/`chExt`/`rot`/`flipH`/`flipV` at all, it
///   only relocates the inner group's own position (exactly mirroring how
///   `emit_group`'s own doc comment already treats a group's own
///   `p:grpSpPr` as "reached through, never itself the edit target" one
///   layer up).
///
/// `None` when the matched variant has no `a:xfrm` to rewrite at all (the
/// SAME cases `crate::edit::node_xfrm`'s own doc comment enumerates) --
/// [`crate::edit::ungroup_shapes_and_reserialize`]'s own read-only
/// validation pass already rejects every one of these with
/// [`crate::edit::EditError::UngroupChildHasNoXfrm`] before this function
/// is ever reached in practice; this function stays total (REL-REQ-5)
/// rather than assuming that invariant with an `unwrap`/panic.
pub(super) fn emit_group_child_with_rewritten_xfrm(
    tree: &RawTree,
    node: &ShapeNode,
    xfrm_edit: XfrmEdit,
) -> Option<Vec<u8>> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
            let sp_pr = s.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &s.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                s.at.node,
                &merged_content(&items, &s.unknown),
            ))
        }
        ShapeNode::Picture(p) => {
            let sp_pr = p.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let items = [RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            Some(wrap_element(
                tree,
                p.at.node,
                &merged_content(&items, &p.unknown),
            ))
        }
        ShapeNode::GraphicFrame(gf) => {
            let xfrm = gf.xfrm.as_ref()?;
            let xfrm_bytes = emit_xfrm(tree, xfrm, xfrm_edit)?;
            let items = [RawTypedChild {
                ordinal: Some(xfrm.at.ordinal),
                bytes: xfrm_bytes,
            }];
            Some(wrap_element(
                tree,
                gf.at.node,
                &merged_content(&items, &gf.unknown),
            ))
        }
        ShapeNode::Group(g) => {
            let sp_pr = g.grp_sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            for child in &g.children {
                items.push(raw_typed(tree, child.at()));
            }
            Some(wrap_element(
                tree,
                g.at.node,
                &merged_content(&items, &g.unknown),
            ))
        }
    }
}

/// `p:spTree` (ungroup path): every existing top-level shape NOT the
/// target group wrapped verbatim, in original document order; the target
/// group's own top-level slot is dropped entirely (no [`RawTypedChild`]
/// carries its former ordinal -- [`emit_children`](xenon_xml::emit::emit_children)'s own documented
/// deletion projection degrades any bag content anchored to it to the
/// nearest surviving predecessor, the exact mechanism
/// [`crate::edit::ungroup_shapes_and_reserialize`]'s own doc comment leans
/// on) and replaced, at that same position, by every one of its own
/// children -- each rewritten via [`emit_group_child_with_rewritten_xfrm`],
/// each given `ordinal: None` (freshly-promoted content never attracts an
/// anchor -- [`xenon_xml::emit::TypedChild::ordinal`]'s own doc comment,
/// the identical convention `emit_sp_tree_with_appended_shape`'s own new
/// shape already uses) -- so this whole run of promoted children lands
/// exactly where the group itself used to sit, in their own original
/// relative order, and nowhere else.
///
/// `child_edits` must be the same length as, and in the same order as, the
/// target group's own `children` -- [`crate::edit::ungroup_shapes_and_reserialize`]'s
/// own contract, built from the SAME already-mutated
/// [`crate::tree::GroupShape::children`] this function re-walks. `None`
/// when `group_id` does not resolve to a top-level [`ShapeNode::Group`],
/// or when the length mismatches -- both caller-invariant violations,
/// never expected to fire in practice (REL-REQ-5: reported, not panicked).
fn emit_sp_tree_with_ungrouped_group(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    group_id: ObjectId,
    child_edits: &[XfrmEdit],
) -> Option<Vec<u8>> {
    let mut items: Vec<RawTypedChild> =
        Vec::with_capacity(shape_tree.shapes.len() + child_edits.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && node.id() == group_id {
            let ShapeNode::Group(group) = node else {
                return None;
            };
            if group.children.len() != child_edits.len() {
                return None;
            }
            found = true;
            for (child, xfrm_edit) in group.children.iter().zip(child_edits.iter()) {
                let bytes = emit_group_child_with_rewritten_xfrm(tree, child, *xfrm_edit)?;
                items.push(RawTypedChild {
                    ordinal: None,
                    bytes,
                });
            }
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

/// The ungroup path's own top-level entry point -- mirrors
/// [`emit_part_with_new_group`]'s own identical wrap-up
/// ([`wrap_part_root`]).
pub fn emit_part_with_ungrouped_group(
    tree: &RawTree,
    lifted: &LiftedPart,
    group_id: ObjectId,
    child_edits: &[XfrmEdit],
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_ungrouped_group(tree, &lifted.tree, group_id, child_edits)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}
