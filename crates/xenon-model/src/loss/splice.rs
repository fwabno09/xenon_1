//! Finding a spliced child by where it sits, and telling the two halves
//! of a split run.

use super::tree_helpers::{
    child_paths, element_attrs, element_children, element_outer_content, eq_bytes, tag_name,
};
use xenon_xml::rawtree::RawTree;

/// [`EditOpKind::ParagraphInserted`](super::op_kind::EditOpKind::ParagraphInserted)/[`EditOpKind::RunInserted`](super::op_kind::EditOpKind::RunInserted)'s own
/// middle-splice-position precheck ingredient — the module doc comment's
/// own "can a caller-supplied exact index bypass `align_children`'s own
/// guessing entirely" question, answered here: yes, by generalizing
/// [`EditOpKind::ShapeDuplicated`](super::op_kind::EditOpKind::ShapeDuplicated)'s own "virtual splice, byte-compare the
/// remainder" technique from IDENTITY-based location (that variant's own
/// `new_id` lookup via [`find_shape_node`](super::target::find_shape_node)) to POSITION-based location,
/// since [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::insert_run_and_reserialize`] already hand this module
/// the fresh element's own exact splice index (`at_index`/`at_run_index`)
/// — there is no identity left to resolve at all, only a position to
/// trust-but-verify.
///
/// `container`/`container_path` name the AFTER-tree parent whose direct
/// children are being spliced (`p:txBody` for a paragraph insert, the
/// target `a:p` for a run insert); `before_container` is that SAME
/// element's own BEFORE-tree counterpart (already resolved by the caller
/// — this function never itself decides which node on each side
/// corresponds to the other, only what happens once both are known).
/// `index` is the claimed splice position (`at_index`/`at_run_index`,
/// already cast to `usize`); `tag_matches` recognizes which AFTER-tree
/// direct children are candidates for "the fresh element" at all — `a:p`
/// alone for a paragraph insert (paragraph_index's own definition, the
/// same tag [`find_paragraph_in_shape`](super::target::find_paragraph_in_shape) filters on), or any of
/// `is_run_like_tag`'s three tags for a run insert (`at_run_index`'s own
/// combined index space, the same tags `find_run_in_shape` filters on).
///
/// Returns the fresh element's own `(node, path)` pair — `path` computed
/// by the SAME [`child_paths`] scheme every path in this module already
/// uses, so it is guaranteed (not merely expected) to end in
/// `{tag}#{index}` exactly, by construction of how [`child_paths`] numbers
/// same-tag siblings in document order — **only when the remainder
/// congruence holds**: `container`'s own AFTER-tree children, with the
/// `index`-th `tag_matches`-satisfying one removed, must reproduce
/// `before_container`'s own FULL BEFORE-tree children list byte-for-byte
/// ([`element_outer_content`]), position for position — covering every
/// direct child, not only same-tag ones, the identical "check every
/// direct child, not just elements" conservatism
/// [`container_children_multiset_equal`](super::tree_helpers::container_children_multiset_equal)/[`EditOpKind::ShapeDuplicated`](super::op_kind::EditOpKind::ShapeDuplicated)'s
/// own precheck already apply one container level up. `None` for every
/// failure mode (wrong child-count delta, `index` out of range for
/// `tag_matches`-satisfying children, or any single byte mismatch
/// anywhere in the remainder) — a caller that receives `None` falls
/// through to the ordinary `align_children`-driven walk exactly as if
/// this function did not exist, the same safe-failure shape every other
/// precheck in this module already guarantees.
///
/// **Why this is sound at ANY splice position, unlike
/// `align_children`'s own tag-only `ChildSig`**: this check never asks
/// "which children align with which" at all — it asks the strictly
/// stronger question "does removing exactly one candidate reproduce the
/// other side exactly", which `align_children`'s own same-tag-run
/// ambiguity cannot corrupt because no LCS/backtracking is involved.
/// `crate::emit::emit_txbody_with_paragraph_op`/
/// `crate::emit::emit_paragraph_run_op`'s own doc comments confirm the
/// real writer behavior this leans on: every pre-existing paragraph/run on
/// EITHER side of the splice point is pushed verbatim, by array position
/// alone, with the fresh element's own bytes carrying no source span at
/// all (`ordinal: None`) — so a GENUINE clean splice always satisfies this
/// congruence, and the same-tag-sibling-shifted negative case
/// (`crates/xenon-model/tests/loss.rs`'s own
/// `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`)
/// proves a genuine SECOND, unclaimed edit landing on a shifted survivor
/// breaks this congruence rather than being silently absorbed by it.
pub(super) fn locate_spliced_child_by_position(
    before: &RawTree,
    before_container: usize,
    after: &RawTree,
    after_container: usize,
    after_container_path: &str,
    index: usize,
    tag_matches: fn(&[u8]) -> bool,
) -> Option<(usize, String)> {
    let before_children: Vec<usize> = element_children(before, before_container).to_vec();
    let a_pairs = child_paths(after, after_container, after_container_path);
    if a_pairs.len() != before_children.len() + 1 {
        return None;
    }
    let (new_node, new_path) = a_pairs
        .iter()
        .filter(|(n, _)| tag_name(after, *n).is_some_and(tag_matches))
        .nth(index)?
        .clone();
    let new_pos = a_pairs.iter().position(|(n, _)| *n == new_node)?;

    let mut before_iter = before_children.iter();
    for (i, (a_node, _)) in a_pairs.iter().enumerate() {
        if i == new_pos {
            continue;
        }
        let Some(&b_node) = before_iter.next() else {
            return None;
        };
        if !eq_bytes(
            element_outer_content(before, b_node),
            element_outer_content(after, *a_node),
        ) {
            return None;
        }
    }
    if before_iter.next().is_some() {
        return None;
    }
    Some((new_node, new_path))
}

/// [`EditOpKind::RunSplit`](super::op_kind::EditOpKind::RunSplit)'s own precheck: is `half` (in `after`) the run
/// `original` (in `before`) in everything but its text? Both must be
/// `a:r`, with equal attributes, the same children in the same order, and
/// every child except `a:t` byte-for-byte equal.
pub(super) fn run_is_half_of(
    before: &RawTree,
    original: usize,
    after: &RawTree,
    half: usize,
) -> bool {
    let is_r = |tree: &RawTree, n: usize| tag_name(tree, n) == Some(b"a:r".as_slice());
    if !is_r(before, original) || !is_r(after, half) {
        return false;
    }
    if element_attrs(before, original) != element_attrs(after, half) {
        return false;
    }
    let b_kids = element_children(before, original);
    let a_kids = element_children(after, half);
    b_kids.len() == a_kids.len()
        && b_kids.iter().zip(a_kids).all(|(&b, &a)| {
            let (b_tag, a_tag) = (tag_name(before, b), tag_name(after, a));
            b_tag == a_tag
                && (b_tag == Some(b"a:t".as_slice())
                    || eq_bytes(
                        element_outer_content(before, b),
                        element_outer_content(after, a),
                    ))
        })
}
