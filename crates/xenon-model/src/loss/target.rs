//! Target-path resolution: from the shape, paragraph or run an op named
//! to its node in the tree.

use super::tree_helpers::{
    child_paths, element_attrs, element_children, eq_bytes, has_tag, is_element, root_path,
    tag_name,
};
use super::types::EditTarget;
use crate::object_id::ObjectId;
use xenon_xml::rawtree::RawTree;

/// Recursive walk mirroring `crate::edit::find_shape_mut`'s own traversal
/// (`p:sp`/`p:cxnSp` at any depth inside zero or more `p:grpSp`), but over
/// a raw, not-yet-lifted [`RawTree`] — this module never lifts either
/// side (only [`RawTree::parse`]), keeping its own trust surface to
/// exactly the two things SPEC-03 IO-A4 names (the container reader and a
/// parse), never the model layer above it.
///
/// Returns `(node_index, path)` for the first `p:sp`/`p:cxnSp` whose own
/// `p:nvSpPr/p:cNvPr`/`p:nvCxnSpPr/p:cNvPr` `@id`, run through
/// [`ObjectId::derive_shape`] against `part_name`, equals `shape_id`.
///
/// **Stated limitation**: does not replicate `lift.rs`'s own `:dup`
/// suffixing for duplicate `cNvPr` ids (SPEC-01 §5/B.4/B.23) — the first
/// document-order match wins unconditionally, same as
/// `crate::edit::find_shape_mut`'s own walk for the FIRST occurrence, but
/// this function has no equivalent of B.23's `:dup1` addressing for a
/// SECOND one. Every fixture this module's own tests use has unique ids,
/// so this is a narrow, honestly-stated gap, not a silently-assumed one.
pub(super) fn find_shape_node(
    tree: &RawTree,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    let (sp_tree, sp_tree_path) =
        find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"spTree")?;
    find_shape_in(tree, sp_tree, &sp_tree_path, part_name, shape_id)
}

/// Depth-first search from `node` for the first descendant-or-self element
/// whose tag NAME ends with `suffix` — used once, to find `*:spTree`
/// without hardcoding a namespace-URI resolution this module deliberately
/// does not build (see the module doc comment's "Path anchoring" section).
pub(super) fn find_by_tag_suffix(
    tree: &RawTree,
    node: usize,
    path: &str,
    suffix: &[u8],
) -> Option<(usize, String)> {
    if tag_name(tree, node).is_some_and(|n| n.ends_with(suffix)) {
        return Some((node, path.to_string()));
    }
    for (child, child_path) in child_paths(tree, node, path) {
        if is_element(tree, child) {
            if let Some(found) = find_by_tag_suffix(tree, child, &child_path, suffix) {
                return Some(found);
            }
        }
    }
    None
}

/// Search `node`'s own children for a `p:sp`/`p:cxnSp` matching `shape_id`,
/// recursing into `p:grpSp` children (any depth) exactly like
/// `crate::edit::find_shape_mut`'s own walk over the lifted tree.
fn find_shape_in(
    tree: &RawTree,
    node: usize,
    path: &str,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    for (child, child_path) in child_paths(tree, node, path) {
        if has_tag(tree, child, b"p:sp") || has_tag(tree, child, b"p:cxnSp") {
            if let Some(id) = cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:graphicFrame") {
            // A table or chart frame: its id sits under `p:nvGraphicFramePr`.
            if let Some(id) = nv_cnvpr_id(tree, child, b"p:nvGraphicFramePr") {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:pic") {
            // A picture is a transform target too
            // (`crate::edit::find_transform_container_mut`), and the paths
            // a transform's contract names -- `p:spPr/a:xfrm` and its
            // children -- are spelled the same under a `p:pic`. Without
            // this arm a moved picture was a target this module could not
            // find, and so an edit it could not vouch for.
            if let Some(id) = pic_cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:grpSp") {
            if let Some(found) = find_shape_in(tree, child, &child_path, part_name, shape_id) {
                return Some(found);
            }
        }
    }
    None
}

/// A node's own authored `cNvPr@id`, read from its `nv_tag` child's
/// `p:cNvPr` grandchild -- for the kinds [`cnvpr_id`] deliberately does
/// not reach (see [`pic_cnvpr_id`] for why that one is not widened).
fn nv_cnvpr_id(tree: &RawTree, node: usize, nv_tag: &[u8]) -> Option<u32> {
    for &child in element_children(tree, node) {
        if has_tag(tree, child, nv_tag) {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// A `p:pic` element's own authored `cNvPr@id`, read from its `p:nvPicPr`
/// child's `p:cNvPr` grandchild -- [`cnvpr_id`]'s scheme one tag over.
/// A function of its own for the reason [`group_cnvpr_id`] is: widening
/// [`cnvpr_id`] itself would widen the reach of every existing caller of
/// it, and only target resolution is meant to reach pictures.
fn pic_cnvpr_id(tree: &RawTree, pic_node: usize) -> Option<u32> {
    for &child in element_children(tree, pic_node) {
        if has_tag(tree, child, b"p:nvPicPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// [`EditOpKind::ShapesReordered`](super::op_kind::EditOpKind::ShapesReordered)'s own locate step: `shape_id`'s own
/// IMMEDIATE PARENT container (the `p:spTree`/`p:grpSp` element whose direct
/// children list `shape_id` is a member of), not the shape itself --
/// [`find_shape_node`] already returns the shape's own node, which is one
/// level too deep for a caller that needs to enumerate the shape's own
/// SIBLINGS ([`container_children_multiset_equal`](super::tree_helpers::container_children_multiset_equal)'s own need). Same walk,
/// same reach and the same stated `p:sp`/`p:cxnSp`-only limitation
/// [`find_shape_node`]'s own doc comment already states (never modified
/// here -- this is a parallel, differently-shaped return, not an edit to
/// that function or [`find_shape_in`]), just returning the PARENT `node`
/// once a match is found among its own direct children instead of the
/// matched child itself.
pub(super) fn find_shape_container(
    tree: &RawTree,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    let (sp_tree, sp_tree_path) =
        find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"spTree")?;
    find_shape_container_in(tree, sp_tree, &sp_tree_path, part_name, shape_id)
}

/// [`find_shape_container`]'s own recursive step -- mirrors [`find_shape_in`]
/// exactly, except a match returns `(node, path)` (the PARENT currently
/// being scanned) rather than `(child, child_path)` (the matched shape
/// itself).
fn find_shape_container_in(
    tree: &RawTree,
    node: usize,
    path: &str,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    for (child, child_path) in child_paths(tree, node, path) {
        if has_tag(tree, child, b"p:sp") || has_tag(tree, child, b"p:cxnSp") {
            if let Some(id) = cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((node, path.to_string()));
                }
            }
        } else if has_tag(tree, child, b"p:grpSp") {
            if let Some(found) =
                find_shape_container_in(tree, child, &child_path, part_name, shape_id)
            {
                return Some(found);
            }
        }
    }
    None
}

/// A `p:sp`/`p:cxnSp` element's own authored `cNvPr@id`, read straight from
/// its `p:nvSpPr`/`p:nvCxnSpPr` child's own `p:cNvPr` grandchild — the raw
/// counterpart of what [`crate::lift`] captures into the typed model, read
/// here without lifting (see [`find_shape_node`]'s own doc comment for
/// why).
fn cnvpr_id(tree: &RawTree, shape_node: usize) -> Option<u32> {
    for &child in element_children(tree, shape_node) {
        if has_tag(tree, child, b"p:nvSpPr") || has_tag(tree, child, b"p:nvCxnSpPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// A `p:grpSp` element's own authored `cNvPr@id`, read straight from its
/// `p:nvGrpSpPr` child's own `p:cNvPr` grandchild -- [`cnvpr_id`]'s own
/// scheme one tag over, for [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own AFTER-tree
/// group lookup ([`find_direct_group_child`]). Never shares a body with
/// [`cnvpr_id`]: that function's own reach is deliberately `p:sp`/`p:cxnSp`
/// only (its own doc comment / [`find_shape_node`]'s own doc comment), and
/// widening it to also accept `p:nvGrpSpPr` would silently widen every
/// EXISTING caller's own reach along with it -- a new, narrow function is
/// the smaller, more honest diff.
fn group_cnvpr_id(tree: &RawTree, grp_sp_node: usize) -> Option<u32> {
    for &child in element_children(tree, grp_sp_node) {
        if has_tag(tree, child, b"p:nvGrpSpPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own AFTER-tree locate step: `group_id`'s
/// own `p:grpSp` node among `container`'s DIRECT children only --
/// [`crate::edit::group_shapes_and_reserialize`]'s own fresh group is
/// always a brand-new TOP-LEVEL `p:spTree` child (that function's own doc
/// comment: "at the position of the earliest target among the part's own
/// top-level siblings"), never nested, so unlike [`find_shape_container`]'s
/// own recursive reach into `p:grpSp` descendants (needed there because a
/// REORDER target can be nested), this walk never recurses at all.
pub(super) fn find_direct_group_child(
    tree: &RawTree,
    container: usize,
    part_name: &str,
    group_id: ObjectId,
) -> Option<usize> {
    for &child in element_children(tree, container) {
        if has_tag(tree, child, b"p:grpSp") {
            if let Some(id) = group_cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == group_id {
                    return Some(child);
                }
            }
        }
    }
    None
}

/// From an already-located shape, walk to the `paragraph_index`-th `a:p`
/// (among `a:p` children of `p:txBody` only) — the raw-tree counterpart of
/// [`crate::edit::set_paragraph_alignment_and_reserialize`]'s own
/// `body.paragraphs.get(paragraph_index)` over the lifted model, and the
/// shared first half of [`find_run_in_shape`] (factored out when
/// [`EditTarget::Paragraph`] landed rather than duplicated, so the two
/// target kinds can never disagree about which `a:p` a given index names).
pub(super) fn find_paragraph_in_shape(
    tree: &RawTree,
    shape_node: usize,
    shape_path: &str,
    paragraph_index: u32,
) -> Option<(usize, String)> {
    let (txbody, txbody_path) = child_paths(tree, shape_node, shape_path)
        .into_iter()
        .find(|(c, _)| has_tag(tree, *c, b"p:txBody"))?;
    child_paths(tree, txbody, &txbody_path)
        .into_iter()
        .filter(|(c, _)| has_tag(tree, *c, b"a:p"))
        .nth(paragraph_index as usize)
}

/// From an already-located shape, walk to the `paragraph_index`-th `a:p`
/// ([`find_paragraph_in_shape`]) then the `run_index`-th run-like child
/// (`a:r`/`a:br`/`a:fld` together, document order) -- exactly the identity
/// `crate::edit::find_run_mut` resolves over the lifted model, walked
/// here over the raw tree instead.
fn find_run_in_shape(
    tree: &RawTree,
    shape_node: usize,
    shape_path: &str,
    paragraph_index: u32,
    run_index: u32,
) -> Option<(usize, String)> {
    let (para, para_path) = find_paragraph_in_shape(tree, shape_node, shape_path, paragraph_index)?;
    child_paths(tree, para, &para_path)
        .into_iter()
        .filter(|(c, _)| {
            has_tag(tree, *c, b"a:r") || has_tag(tree, *c, b"a:br") || has_tag(tree, *c, b"a:fld")
        })
        .nth(run_index as usize)
}

/// [`EditTarget`] resolution entry point — see [`find_shape_node`]/
/// [`find_run_in_shape`]'s own doc comments for the walk itself.
///
/// [`EditTarget::Part`] is resolved FIRST, separately from the other three
/// variants: it names no shape at all
/// ([`EditTarget::shape_id`] returns `None` for it), so it cannot go
/// through [`find_shape_node`] the way [`EditTarget::Run`]/
/// [`EditTarget::Paragraph`]/[`EditTarget::Shape`] do — it resolves
/// directly to `p:cSld`'s own path via [`find_by_tag_suffix`], the same
/// depth-first "find by tag-name suffix" walk [`find_shape_node`] already
/// uses to locate `p:spTree` (one level further UP the tree here: `p:cSld`
/// is `p:spTree`'s own parent, `CT_CommonSlideData`'s root element).
pub(super) fn resolve_target_path(
    tree: &RawTree,
    part_name: &str,
    target: EditTarget,
) -> Option<String> {
    if matches!(target, EditTarget::Part) {
        let (_, csld_path) =
            find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"cSld")?;
        return Some(csld_path);
    }
    let (shape_node, shape_path) = find_shape_node(tree, part_name, target.shape_id()?)?;
    match target {
        EditTarget::Shape { .. } => Some(shape_path),
        EditTarget::Paragraph {
            paragraph_index, ..
        } => {
            find_paragraph_in_shape(tree, shape_node, &shape_path, paragraph_index).map(|(_, p)| p)
        }
        EditTarget::Run {
            paragraph_index,
            run_index,
            ..
        } => find_run_in_shape(tree, shape_node, &shape_path, paragraph_index, run_index)
            .map(|(_, p)| p),
        // Unreachable: the `matches!` guard above already returned for
        // this arm. Kept as a graceful `None` rather than a panic macro
        // (REL-REQ-5) — this module's own standing "never a default/
        // silently-wrong value, but also never an avoidable panic on an
        // input this function's own control flow already ruled out"
        // posture.
        EditTarget::Part => None,
    }
}
