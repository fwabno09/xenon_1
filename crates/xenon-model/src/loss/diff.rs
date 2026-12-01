//! Structural diffing of two XML trees.

use super::tree_helpers::{
    child_paths, element_attrs, element_children, element_inner_content, is_element, tag_name,
};
use super::types::DeltaKind;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};

/// One structural delta found while walking the touched part's before/after
/// trees — the private, part-relative counterpart of [`LossRow`](super::types::LossRow) (which
/// additionally carries `part`, attached once the caller's own
/// `touched_part` is known).
pub(super) struct Delta {
    pub(super) path: String,
    pub(super) kind: DeltaKind,
}

/// Recursive structural diff of two matched elements (same tag, established
/// by the caller): attributes via [`diff_attrs`], then either a span-based
/// text-content compare (see the module doc comment's "Text-content
/// comparison" section) when neither side has any Element-kind child, or a
/// child-by-child structural alignment via [`align_children`] otherwise.
///
/// `suppress_children_of` -- [`EditOpKind::ShapesReordered`](super::op_kind::EditOpKind::ShapesReordered)'s own bypass:
/// a set of BEFORE-tree node indices whose own children this walk must
/// never descend into (attrs are still diffed normally either way; only the
/// children-alignment step below is skipped). [`detect_losses`](super::detect::detect_losses) populates
/// this, before this function is ever first called, with exactly the
/// containers whose direct-children-multiset it has already independently
/// proven equal ([`container_children_multiset_equal`](super::tree_helpers::container_children_multiset_equal)) -- empty for every
/// other caller and every other [`EditOpKind`](super::op_kind::EditOpKind), so this parameter is a
/// total no-op for the rest of this module's own existing contracts.
pub(super) fn diff_element(
    before: &RawTree,
    b_node: usize,
    after: &RawTree,
    a_node: usize,
    path: &str,
    suppress_children_of: &[usize],
    rows: &mut Vec<Delta>,
) {
    let (Some(b_attrs), Some(a_attrs)) =
        (element_attrs(before, b_node), element_attrs(after, a_node))
    else {
        return; // caller only ever pairs two elements; defensive (REL-REQ-5)
    };
    diff_attrs(b_attrs, a_attrs, path, rows);

    if suppress_children_of.contains(&b_node) {
        // EditOpKind::ShapesReordered's own bypass: this container's own
        // direct children already independently proven to form the same
        // byte-span multiset before and after (detect_losses's own
        // pre-check) -- skip align_children/diff_element descent entirely
        // rather than let its tag-only ChildSig matching manufacture
        // spurious deltas out of a same-tag permutation. The container's
        // own attrs (just above) are NOT skipped -- only ITS children are.
        return;
    }

    let b_children = element_children(before, b_node);
    let a_children = element_children(after, a_node);
    let b_has_elem = b_children.iter().any(|&c| is_element(before, c));
    let a_has_elem = a_children.iter().any(|&c| is_element(after, c));

    if !b_has_elem && !a_has_elem {
        let bc = element_inner_content(before, b_node);
        let ac = element_inner_content(after, a_node);
        if bc != ac {
            rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::TextChanged {
                    before: String::from_utf8_lossy(bc).into_owned(),
                    after: String::from_utf8_lossy(ac).into_owned(),
                },
            });
        }
        return;
    }

    let b_pairs = child_paths(before, b_node, path);
    let a_pairs = child_paths(after, a_node, path);
    let b_ids: Vec<usize> = b_pairs.iter().map(|(i, _)| *i).collect();
    let a_ids: Vec<usize> = a_pairs.iter().map(|(i, _)| *i).collect();
    let aligned = align_children(&b_ids, before, &a_ids, after);

    for (b_opt, a_opt) in aligned {
        match (b_opt, a_opt) {
            (Some(bi), Some(ai)) => match (&before.node(bi).kind, &after.node(ai).kind) {
                (RawKind::Element { .. }, RawKind::Element { .. }) => {
                    let child_path = a_pairs
                        .iter()
                        .find(|(i, _)| *i == ai)
                        .map(|(_, p)| p.clone())
                        .unwrap_or_else(|| path.to_string());
                    diff_element(
                        before,
                        bi,
                        after,
                        ai,
                        &child_path,
                        suppress_children_of,
                        rows,
                    );
                }
                (RawKind::Text, RawKind::Text) => {
                    let bt = before.bytes(before.node(bi).span);
                    let at = after.bytes(after.node(ai).span);
                    if bt != at {
                        rows.push(Delta {
                            path: path.to_string(),
                            kind: DeltaKind::TextChanged {
                                before: String::from_utf8_lossy(bt).into_owned(),
                                after: String::from_utf8_lossy(at).into_owned(),
                            },
                        });
                    }
                }
                _ => {
                    let bt = before.bytes(before.node(bi).span);
                    let at = after.bytes(after.node(ai).span);
                    if bt != at {
                        rows.push(Delta {
                            path: path.to_string(),
                            kind: DeltaKind::NonElementNodeChanged,
                        });
                    }
                }
            },
            (Some(bi), None) => rows.push(Delta {
                path: path.to_string(),
                kind: removed_kind(before, bi),
            }),
            (None, Some(ai)) => {
                let a_path = a_pairs
                    .iter()
                    .find(|(i, _)| *i == ai)
                    .map(|(_, p)| p.clone())
                    .unwrap_or_else(|| path.to_string());
                emit_inserted_subtree(after, ai, path, &a_path, rows);
            }
            (None, None) => {}
        }
    }
}

fn removed_kind(tree: &RawTree, node: usize) -> DeltaKind {
    match tag_name(tree, node) {
        Some(name) => DeltaKind::ElementRemoved {
            tag: String::from_utf8_lossy(name).into_owned(),
        },
        None => DeltaKind::NonElementNodeChanged,
    }
}

/// Recursively decomposes a freshly-inserted subtree into the same
/// granularity [`contract_covers`](super::contracts::contract_covers)'s existing clauses already expect for an
/// insert under an EXISTING parent ([`diff_attrs`]/the text-content-compare
/// branch of [`diff_element`]) — one [`DeltaKind::ElementInserted`] row per
/// element (anchored at its own parent's path, the same convention
/// [`removed_kind`] already uses), one [`DeltaKind::AttributeAdded`] row per
/// attribute (anchored at the OWNING element's own path), and either one
/// [`DeltaKind::TextChanged`] row for a text-only element's own fresh
/// content or a recursive descent into every element child — mirroring
/// [`diff_element`]'s own "does either side have an element child"
/// branch exactly, so a freshly-inserted `<a:t>Hello</a:t>` still produces
/// the identical `TextChanged`-at-`a:t`'s-own-path shape an existing `<a:t>`
/// gaining new text already does.
///
/// **Why this exists**: a whole freshly-inserted subtree used to collapse
/// into ONE coarse [`DeltaKind::ElementInserted`] row with no attribute
/// detail — silently letting ANY ONE contract that recognizes the
/// subtree's own top tag explain the WHOLE subtree regardless of which
/// attributes it actually carries. Concretely, [`EditOpKind::
/// ShapeOffsetSet`] through [`EditOpKind::ShapeFlipVSet`](super::op_kind::EditOpKind::ShapeFlipVSet) all share one
/// `fresh_xfrm` clause for "a fresh `<a:xfrm>` appeared" — so claiming
/// only [`EditOpKind::ShapeRotationSet`](super::op_kind::EditOpKind::ShapeRotationSet) against a call that *also* set a
/// fresh offset used to report the whole edit clean, the offset silently
/// unclaimed. An independent review of this module found and demonstrated
/// this by direct execution before this function existed. Recursing into
/// the fresh subtree gives every attribute its own path-anchored row,
/// which the existing per-attribute clauses (`delta.path == off &&
/// (attr_touch("x") || attr_touch("y")))`, already written for the
/// "attribute added to an EXISTING element" case) now also correctly gate
/// for the "element itself is fresh" case, with no change to
/// [`contract_covers`](super::contracts::contract_covers) itself needed — the coarse top-level
/// `ElementInserted` row remains cheaply explained by any contributing op
/// (correctly — *something* did create the element), but the attributes
/// nested inside it are no longer free.
pub(super) fn emit_inserted_subtree(
    tree: &RawTree,
    node: usize,
    anchor_path: &str,
    own_path: &str,
    rows: &mut Vec<Delta>,
) {
    let RawKind::Element { name, attrs, .. } = &tree.node(node).kind else {
        rows.push(Delta {
            path: anchor_path.to_string(),
            kind: DeltaKind::NonElementNodeChanged,
        });
        return;
    };
    rows.push(Delta {
        path: anchor_path.to_string(),
        kind: DeltaKind::ElementInserted {
            tag: String::from_utf8_lossy(name).into_owned(),
        },
    });
    for attr in attrs.iter() {
        rows.push(Delta {
            path: own_path.to_string(),
            kind: DeltaKind::AttributeAdded {
                attr: String::from_utf8_lossy(&attr.name).into_owned(),
                value: String::from_utf8_lossy(&attr.value_raw).into_owned(),
            },
        });
    }

    if element_children(tree, node)
        .iter()
        .any(|&c| is_element(tree, c))
    {
        for (child, child_path) in child_paths(tree, node, own_path) {
            if is_element(tree, child) {
                emit_inserted_subtree(tree, child, own_path, &child_path, rows);
            }
        }
    } else {
        let content = element_inner_content(tree, node);
        if !content.is_empty() {
            rows.push(Delta {
                path: own_path.to_string(),
                kind: DeltaKind::TextChanged {
                    before: String::new(),
                    after: String::from_utf8_lossy(content).into_owned(),
                },
            });
        }
    }
}

/// Order-independent attribute-map diff (name -> value), document-order
/// input, name-keyed comparison — App K B.20's own "attr sets" fact.
fn diff_attrs(before: &[RawAttr], after: &[RawAttr], path: &str, rows: &mut Vec<Delta>) {
    for b in before {
        match after.iter().find(|a| a.name == b.name) {
            None => rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeRemoved {
                    attr: String::from_utf8_lossy(&b.name).into_owned(),
                    value: String::from_utf8_lossy(&b.value_raw).into_owned(),
                },
            }),
            Some(a) if a.value_raw != b.value_raw => rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeChanged {
                    attr: String::from_utf8_lossy(&b.name).into_owned(),
                    before: String::from_utf8_lossy(&b.value_raw).into_owned(),
                    after: String::from_utf8_lossy(&a.value_raw).into_owned(),
                },
            }),
            Some(_) => {}
        }
    }
    for a in after {
        if !before.iter().any(|b| b.name == a.name) {
            rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeAdded {
                    attr: String::from_utf8_lossy(&a.name).into_owned(),
                    value: String::from_utf8_lossy(&a.value_raw).into_owned(),
                },
            });
        }
    }
}

/// One child's alignment signature: element kind is keyed by its own exact
/// tag name; every non-element kind is keyed by a fixed per-kind label.
/// Two children align (are treated as "the same position, diff their own
/// content") iff their signatures are equal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChildSig<'a> {
    Element(&'a [u8]),
    Other(&'a str),
}

fn child_sig(tree: &RawTree, node: usize) -> ChildSig<'_> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => ChildSig::Element(name),
        other => ChildSig::Other(non_element_kind_label(other)),
    }
}

pub(super) fn non_element_kind_label(kind: &RawKind) -> &'static str {
    match kind {
        RawKind::Element { .. } => "#element",
        RawKind::Text => "#text",
        RawKind::CData => "#cdata",
        RawKind::Comment => "#comment",
        RawKind::Pi => "#pi",
        RawKind::Decl => "#decl",
        RawKind::Ref => "#ref",
    }
}

/// LCS-alignment of two children lists by [`ChildSig`] equality: standard
/// dynamic-programming longest-common-subsequence, backtracked into a
/// sequence of matched/removed/inserted pairs. Quadratic in sibling-list
/// length (`O(n*m)` per level) — a deliberate, honestly-noted divergence
/// from IO-A4's own stated `O(total bytes)` complexity bound for the WHOLE
/// package-level algorithm: that bound describes the streaming byte
/// compare across parts (steps 1-3), not a per-part structural diff, which
/// App K B.20's own recipe leaves `diff()` abstract — this is genuinely
/// new work this module adds. Realistic slide XML (dozens of shapes/runs
/// per sibling list, not thousands) keeps this fast in practice; this is a
/// diagnostic tool, not a hot render/layout path.
fn align_children(
    b_ids: &[usize],
    before: &RawTree,
    a_ids: &[usize],
    after: &RawTree,
) -> Vec<(Option<usize>, Option<usize>)> {
    let b_sigs: Vec<ChildSig> = b_ids.iter().map(|&i| child_sig(before, i)).collect();
    let a_sigs: Vec<ChildSig> = a_ids.iter().map(|&i| child_sig(after, i)).collect();
    let n = b_sigs.len();
    let m = a_sigs.len();

    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if b_sigs[i] == a_sigs[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if b_sigs[i] == a_sigs[j] {
            out.push((Some(b_ids[i]), Some(a_ids[j])));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push((Some(b_ids[i]), None));
            i += 1;
        } else {
            out.push((None, Some(a_ids[j])));
            j += 1;
        }
    }
    while i < n {
        out.push((Some(b_ids[i]), None));
        i += 1;
    }
    while j < m {
        out.push((None, Some(a_ids[j])));
        j += 1;
    }
    out
}
