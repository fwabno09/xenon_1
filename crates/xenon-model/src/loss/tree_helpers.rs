//! Small helpers over the raw XML tree.

use super::diff::{non_element_kind_label, Delta};
use super::types::DeltaKind;
use std::collections::BTreeMap;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree, Span};

pub(super) fn tag_name(tree: &RawTree, node: usize) -> Option<&[u8]> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => Some(name),
        _ => None,
    }
}

pub(super) fn is_element(tree: &RawTree, node: usize) -> bool {
    matches!(tree.node(node).kind, RawKind::Element { .. })
}

pub(super) fn element_children(tree: &RawTree, node: usize) -> &[usize] {
    match &tree.node(node).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    }
}

pub(super) fn element_attrs(tree: &RawTree, node: usize) -> Option<&[RawAttr]> {
    match &tree.node(node).kind {
        RawKind::Element { attrs, .. } => Some(attrs),
        _ => None,
    }
}

/// Raw bytes strictly between an element's own start and end tags (empty
/// for a self-closing element) — IO-REQ-25's own "no normalization"
/// span-tiling property applied directly, the same mechanism
/// [`crate::emit`]'s own `wrap_element`/`original_run_props_content`
/// already use to reuse untouched content verbatim.
pub(super) fn element_inner_content(tree: &RawTree, node: usize) -> &[u8] {
    match &tree.node(node).kind {
        RawKind::Element {
            start_tag,
            end_tag,
            empty_form,
            ..
        } => {
            if *empty_form {
                return &[];
            }
            match end_tag {
                Some(et) => tree.bytes(Span {
                    start: start_tag.end,
                    end: et.start,
                }),
                None => &[],
            }
        }
        _ => &[],
    }
}

/// [`EditOpKind::ShapesReordered`](super::op_kind::EditOpKind::ShapesReordered)'s own multiset ingredient -- mirrors
/// [`element_inner_content`] one level WIDER: the element's own start tag
/// through its own end tag INCLUDING both tags themselves (or, for a
/// self-closing element, the whole `<name .../>` span), rather than only
/// what sits strictly between them. Also exact, with no per-kind branch
/// needed at all, for any NON-element node
/// ([`RawKind::Text`]/[`RawKind::Comment`]/[`RawKind::CData`]/...): every
/// [`xenon_xml::rawtree::RawNode::span`] already covers that node's own full extent by
/// construction ([`RawTree::parse`]'s own per-kind push -- an element's
/// `span` is specifically patched to the end-tag's own end once its
/// closing event arrives, exactly reproducing "start tag through end tag";
/// a leaf node's `span` is set once, directly, to its own full extent, no
/// patch needed). So this helper needs no per-kind match at all to be
/// exact for every direct child [`container_children_multiset_equal`]
/// compares -- element siblings AND any interstitial text/whitespace
/// sibling alike.
pub(super) fn element_outer_content(tree: &RawTree, node: usize) -> &[u8] {
    tree.bytes(tree.node(node).span)
}

/// [`EditOpKind::ShapesReordered`](super::op_kind::EditOpKind::ShapesReordered)'s own soundness check: are `b_container`'s
/// (in `before`) and `a_container`'s (in `after`) own DIRECT children the
/// same MULTISET of raw byte spans, order aside? Every direct child
/// (element or not -- [`element_outer_content`]'s own doc comment) is
/// included, not only [`is_element`] ones: a text/whitespace sibling
/// anchored to a reordered shape travels WITH it
/// ([`crate::emit`]'s own top-of-file doc comment, "first REORDER path"
/// paragraph: "an unknown sibling anchored `AfterTyped(k)` follows
/// whichever surviving child originally carried ordinal `k` to that
/// child's NEW array position"), so restricting this check to element
/// children alone would still be sound for a LEGITIMATE reorder, but
/// checking every direct child instead is the more conservative, more
/// literal reading of "the container's direct children form the same
/// multiset" -- it also catches a hand-corrupted byte landing in
/// interstitial whitespace, not only inside a shape's own tags, at no
/// extra cost (this whole check is already `O(n log n)` in one container's
/// own sibling count, not the whole part).
///
/// Sorting before comparing is what makes this ORDER-INDEPENDENT --
/// [`std::vec::Vec::sort_unstable`] is a fine choice here since `&[u8]` has
/// no equal-but-distinguishable elements this check would need to keep
/// stable between (two identical byte spans really are interchangeable for
/// this purpose).
pub(super) fn container_children_multiset_equal(
    before: &RawTree,
    b_container: usize,
    after: &RawTree,
    a_container: usize,
) -> bool {
    let mut b_spans: Vec<&[u8]> = element_children(before, b_container)
        .iter()
        .map(|&c| element_outer_content(before, c))
        .collect();
    let mut a_spans: Vec<&[u8]> = element_children(after, a_container)
        .iter()
        .map(|&c| element_outer_content(after, c))
        .collect();
    b_spans.sort_unstable();
    a_spans.sort_unstable();
    b_spans == a_spans
}

/// [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own soundness check -- the two-level
/// counterpart of [`container_children_multiset_equal`] just above. Are
/// `b_container`'s (in `before`) own direct children the same MULTISET of
/// raw byte spans as `a_container`'s (in `after`) own direct children, with
/// ONE substitution: `a_group_node` (which must itself be one of
/// `a_container`'s own direct children -- every call site locates it via
/// [`find_direct_group_child`](super::target::find_direct_group_child), which only ever returns a direct child)
/// does not contribute its OWN span to the AFTER side at all; instead, EACH
/// of its own direct children contributes its own span individually,
/// EXCEPT its two always-synthesized wrapper children
/// (`p:nvGrpSpPr`/`p:grpSpPr` -- never pre-existing content, see
/// [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own doc comment for why that makes them
/// safe to exclude from a byte-identity check entirely).
///
/// "Unwrapping" this way, then comparing the two resulting multisets with
/// the exact same sort-and-compare [`container_children_multiset_equal`]
/// already uses, is what makes this ONE check simultaneously prove both
/// halves of [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own soundness argument: every
/// relocated shape's own bytes are unchanged, AND every other,
/// non-targeted sibling of `b_container`/`a_container` is unchanged too --
/// see that variant's own doc comment for the full reasoning why a
/// narrower "only compare the targeted subset" check would not, on its
/// own, catch a concurrent edit landing on an untargeted sibling.
pub(super) fn container_children_multiset_equal_with_group_unwrapped(
    before: &RawTree,
    b_container: usize,
    after: &RawTree,
    a_container: usize,
    a_group_node: usize,
) -> bool {
    let mut b_spans: Vec<&[u8]> = element_children(before, b_container)
        .iter()
        .map(|&c| element_outer_content(before, c))
        .collect();
    let mut a_spans: Vec<&[u8]> = Vec::new();
    for &c in element_children(after, a_container) {
        if c == a_group_node {
            for &gc in element_children(after, a_group_node) {
                if !(has_tag(after, gc, b"p:nvGrpSpPr") || has_tag(after, gc, b"p:grpSpPr")) {
                    a_spans.push(element_outer_content(after, gc));
                }
            }
        } else {
            a_spans.push(element_outer_content(after, c));
        }
    }
    b_spans.sort_unstable();
    a_spans.sort_unstable();
    b_spans == a_spans
}

/// [`EditOpKind::ShapesUngrouped`](super::op_kind::EditOpKind::ShapesUngrouped)'s own locate+splice step — the
/// BEFORE-tree mirror of
/// [`container_children_multiset_equal_with_group_unwrapped`]'s own
/// AFTER-tree "unwrap the group" construction, but building an ORDERED LIST
/// rather than an unordered multiset (see that variant's own doc comment
/// for why the two directions need genuinely different checks: dissolving
/// a group's own children are NOT byte-identical to what the group used to
/// carry, so there is no multiset to compare here at all — only whether
/// they land in the RIGHT POSITIONS).
///
/// Builds `sp_tree`'s own direct-children list as it would read if
/// `group_node` (which must itself be one of `sp_tree`'s own direct
/// children — every call site locates it via [`find_direct_group_child`](super::target::find_direct_group_child),
/// which only ever returns a direct child) had already been dissolved and
/// its own real children promoted, in original relative order, into its
/// exact former slot — `crate::emit::emit_sp_tree_with_ungrouped_group`'s
/// own documented behavior, verified rather than assumed by the caller's
/// own subsequent tag-sequence congruence check ([`same_tag_sequence`])
/// against the REAL after-tree.
///
/// `group_node`'s own real (non-wrapper) children are its direct element
/// children other than `p:nvGrpSpPr`/`p:grpSpPr` — the same filter
/// [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own precheck already uses one direction
/// over (`moved_count`), reused here rather than re-derived. `None` when
/// that count does not equal `expected_child_count` — the cheap early bail
/// [`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own precheck already establishes the
/// pattern for, one direction over.
pub(super) fn splice_group_children_into_sp_tree(
    tree: &RawTree,
    sp_tree: usize,
    group_node: usize,
    expected_child_count: usize,
) -> Option<Vec<usize>> {
    let group_children: Vec<usize> = element_children(tree, group_node)
        .iter()
        .copied()
        .filter(|&gc| !(has_tag(tree, gc, b"p:nvGrpSpPr") || has_tag(tree, gc, b"p:grpSpPr")))
        .collect();
    if group_children.len() != expected_child_count {
        return None;
    }
    let sp_tree_children = element_children(tree, sp_tree);
    let mut out = Vec::with_capacity(sp_tree_children.len() + group_children.len());
    for &c in sp_tree_children {
        if c == group_node {
            out.extend_from_slice(&group_children);
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// [`EditOpKind::ShapesUngrouped`](super::op_kind::EditOpKind::ShapesUngrouped)'s own cheap structural bail, run BEFORE
/// the per-pair [`diff_element`](super::diff::diff_element) walk that follows it: do `b_ids` (in
/// `before`) and `a_ids` (in `after`) name the exact same TAG at every
/// position, length included? A pure position-for-position check,
/// deliberately NOT a multiset ([`container_children_multiset_equal`]'s own
/// sort-and-compare shape) — this variant's own positional-pairing
/// argument depends on ORDER being preserved exactly
/// (`crate::emit::emit_sp_tree_with_ungrouped_group`'s own documented
/// behavior), so a permutation that happened to preserve the same MULTISET
/// of tags would still be a real, WRONG pairing here, unlike
/// [`EditOpKind::ShapesReordered`](super::op_kind::EditOpKind::ShapesReordered)/[`EditOpKind::ShapesGrouped`](super::op_kind::EditOpKind::ShapesGrouped)'s own
/// checks, for which order is exactly what changed and is therefore exactly
/// what must be ignored.
pub(super) fn same_tag_sequence(
    before: &RawTree,
    b_ids: &[usize],
    after: &RawTree,
    a_ids: &[usize],
) -> bool {
    b_ids.len() == a_ids.len()
        && b_ids.iter().zip(a_ids).all(|(&b, &a)| {
            matches!(
                (tag_name(before, b), tag_name(after, a)),
                (Some(bn), Some(an)) if eq_bytes(bn, an)
            )
        })
}

/// [`EditOpKind::ShapesUngrouped`](super::op_kind::EditOpKind::ShapesUngrouped)'s own per-CHILD delta contract — the
/// per-promoted-child counterpart of [`contract_covers`](super::contracts::contract_covers)'s own per-op
/// formulas, called directly from [`detect_losses`](super::detect::detect_losses)'s own precheck rather
/// than through [`contract_covers`](super::contracts::contract_covers) itself (this op's own arm in that
/// function is always `false` — see that variant's own doc comment). Keyed
/// by the promoted child's own tag (never an [`EditTarget`](super::types::EditTarget) — this precheck
/// has no per-child `EditTarget` to resolve against, and does not need one:
/// `child_path` alone, resolved directly against the AFTER tree by the
/// caller, already anchors it correctly), tracking
/// `crate::emit::emit_group_child_with_rewritten_xfrm`'s own four-way
/// match exactly: `p:spPr`'s own `a:xfrm` for `p:sp`/`p:cxnSp`/`p:pic`
/// ([`crate::tree::ShapeNode::Shape`]/[`crate::tree::ShapeNode::Connector`]/
/// [`crate::tree::ShapeNode::Picture`]), a DIRECT `p:xfrm` for
/// `p:graphicFrame` ([`crate::tree::ShapeNode::GraphicFrame`] — no
/// `p:spPr` wrapper at all, [`crate::tree::GraphicFrame`]'s own doc
/// comment), `p:grpSpPr`'s own `a:xfrm` for a nested `p:grpSp` child
/// ([`crate::tree::ShapeNode::Group`] — its own further children are
/// copied verbatim, untouched, by
/// `crate::emit::emit_group_child_with_rewritten_xfrm`'s own `Group` arm,
/// so this function needs no recursive case at all, only the nested
/// group's own ONE rewritten `a:xfrm`).
///
/// `ungroup_shapes_and_reserialize`'s own read-only validation pass already
/// rejects every child with no PRE-EXISTING `a:xfrm`
/// ([`crate::edit::EditError::UngroupChildHasNoXfrm`]) before ever mutating
/// one — so, unlike [`EditOpKind::ShapeOffsetSet`](super::op_kind::EditOpKind::ShapeOffsetSet)'s own contract one level
/// up, this function never needs a "fresh `a:xfrm` insertion" clause:
/// `a:xfrm` itself always already exists on this whole path, only its own
/// `a:off`/`a:ext` CHILDREN are ever freshly inserted (when the
/// pre-existing `a:xfrm` lacked one or the other) or have their own
/// `@x`/`@y`/`@cx`/`@cy` value changed. `rot`/`flipH`/`flipV` are NEVER
/// touched by this primitive
/// (`ungroup_shapes_and_reserialize`'s own [`crate::emit::XfrmEdit::attrs`]
/// is always built as [`crate::emit::XfrmAttrsEdit::default`]) — a delta
/// touching any of the three is, correctly, never covered here. Only
/// [`DeltaKind::AttributeAdded`]/[`DeltaKind::AttributeChanged`] are
/// recognized for `@x`/`@y`/`@cx`/`@cy`, deliberately NOT
/// [`DeltaKind::AttributeRemoved`] — [`crate::tree::Xfrm::set_off`]/
/// [`crate::tree::Xfrm::set_ext`] always WRITE a value, never delete one,
/// so a removal can never legitimately be this op's own doing.
pub(super) fn ungroup_child_delta_conforms(
    child_tag: &[u8],
    child_path: &str,
    delta: &Delta,
) -> bool {
    let xfrm = if child_tag == b"p:graphicFrame" {
        format!("{child_path}/p:xfrm#0")
    } else if child_tag == b"p:grpSp" {
        format!("{child_path}/p:grpSpPr#0/a:xfrm#0")
    } else {
        // p:sp / p:cxnSp / p:pic -- every other ShapeNode kind
        // emit_group_child_with_rewritten_xfrm's own match recognizes.
        format!("{child_path}/p:spPr#0/a:xfrm#0")
    };
    let off = format!("{xfrm}/a:off#0");
    let ext = format!("{xfrm}/a:ext#0");
    let inserted_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementInserted { tag } if tag == expect);
    let attr_touch = |name: &str| {
        matches!(
            &delta.kind,
            DeltaKind::AttributeAdded { attr, .. } | DeltaKind::AttributeChanged { attr, .. }
                if attr == name
        )
    };
    (delta.path == xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
        || (delta.path == off && (attr_touch("x") || attr_touch("y")))
        || (delta.path == ext && (attr_touch("cx") || attr_touch("cy")))
}

/// Byte-exact name/tag comparison — a single named helper (rather than ad
/// hoc `==`) so every comparison site in this module works against the
/// same concrete `&[u8]`-vs-`&[u8]` type pairing regardless of whether the
/// caller's own bytes live in a `Vec<u8>` field, a `RawTree`-borrowed
/// slice, or a `b"..."` literal.
pub(super) fn eq_bytes(a: &[u8], b: &[u8]) -> bool {
    a == b
}

pub(super) fn has_tag(tree: &RawTree, node: usize, expected: &[u8]) -> bool {
    tag_name(tree, node).is_some_and(|n| eq_bytes(n, expected))
}

/// This module's own breadcrumb label for one node: its tag name if an
/// element, else [`non_element_kind_label`]'s fixed per-kind marker.
fn child_label(tree: &RawTree, node: usize) -> String {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => String::from_utf8_lossy(name).into_owned(),
        other => non_element_kind_label(other).to_string(),
    }
}

/// Breadcrumb path segments for each of `node`'s own children, keyed by
/// same-tag-sibling position (`label#k` = the k-th child with that exact
/// label, 0-based, [`BTreeMap`] for deterministic-order counting per
/// ARCH-REQ-18 — never `HashMap`) — the ONE path-naming scheme this
/// whole module uses, shared by the generic structural walk
/// ([`diff_element`](super::diff::diff_element)) and the target-locating walk ([`find_shape_node`](super::target::find_shape_node)/
/// `find_run_in_shape`) so a contract can compare path strings the two
/// independently compute without any risk of the two schemes drifting
/// apart. See the module doc comment's "Path anchoring" section.
pub(super) fn child_paths(tree: &RawTree, node: usize, parent_path: &str) -> Vec<(usize, String)> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    element_children(tree, node)
        .iter()
        .map(|&child| {
            let label = child_label(tree, child);
            let idx = counts.entry(label.clone()).or_insert(0);
            let seg = format!("{label}#{idx}");
            *idx += 1;
            (child, format!("{parent_path}/{seg}"))
        })
        .collect()
}

/// The root element's own breadcrumb starting segment (`tag#0` — there is
/// always exactly one root, so its own same-tag-sibling index is trivially
/// `0`).
pub(super) fn root_path(tree: &RawTree) -> String {
    match tag_name(tree, tree.root_index()) {
        Some(name) => format!("{}#0", String::from_utf8_lossy(name)),
        None => "root#0".to_string(),
    }
}
