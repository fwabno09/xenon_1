//! UnknownBag capture: the parse-time half of the B.5/B.47 contract.
//!
//! `emit_children` (xenon-xml) is the write-side merge; this module is the
//! read side that produces its inputs during lift. Walking one element's
//! children in document order, the model's children (the predicate's
//! `true`s, elements only) receive parse-time ordinals `0..` counted over
//! typed siblings; every other child — unknown elements, text runs
//! (whitespace included), comments, CDATA, PIs, references — lands in the
//! part's [`UnknownBag`] with its exact source bytes and a B.47 anchor:
//! [`Anchor::AtStart`] when no typed sibling precedes it (B.5's "or 0"
//! case), [`Anchor::AfterTyped`] with the nearest preceding typed
//! sibling's ordinal otherwise. Capture never produces [`Anchor::AtEnd`]
//! — that anchor exists for mutation-time appends.
//!
//! The bag stores materialized byte copies (`RawTree::bytes(span)`), per
//! the recorded design note: `Part.bytes` stays the serialization
//! authority (IO-REQ-6) and raw trees are droppable-after-lift
//! (IO-REQ-16), so bag entries must own their bytes. REQ: IO-REQ-7
//! (amended v1.7), IO-REQ-25, App K B.5/B.47.

use xenon_xml::emit::{Anchor, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree};

/// One typed child as capture identified it: its parse-time ordinal
/// (0-based, counted over typed siblings only — the identity anchors
/// reference, B.47) and its node index in the source tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapturedTyped {
    /// Parse-time ordinal among typed siblings (the `TypedChild::ordinal`
    /// the writer must report for this child).
    pub ordinal: u32,
    /// Arena index of the child in the captured `RawTree`.
    pub node: usize,
}

/// The capture result for one element: the typed children in document
/// order and the unknown-children bag, ready for `emit_children`.
#[derive(Debug, Clone, Default)]
pub struct CapturedChildren {
    /// Typed children in document order with their parse-time ordinals.
    pub typed: Vec<CapturedTyped>,
    /// Everything else, anchored and byte-verbatim (recorded order).
    pub bag: UnknownBag,
}

/// Capture one element's children (App K B.5 capture side; IO-REQ-7/25).
///
/// `is_typed` is consulted for element children only — non-element nodes
/// are unknown by construction (the model types elements; text inside a
/// typed child belongs to that child's own capture, one level down: B.5
/// "recurses, same rule"). Total on any node index: a non-element target
/// yields an empty capture (IO-REQ-15 posture — no panic path).
pub fn capture_children(
    tree: &RawTree,
    element: usize,
    is_typed: &mut dyn FnMut(&RawTree, usize) -> bool,
) -> CapturedChildren {
    let children: &[usize] = match &tree.node(element).kind {
        RawKind::Element { children, .. } => children,
        _ => return CapturedChildren::default(),
    };

    let mut typed: Vec<CapturedTyped> = Vec::new();
    let mut bag = UnknownBag::new();
    // Ordinal of the nearest preceding typed sibling; None = AtStart zone.
    let mut last_typed: Option<u32> = None;
    let mut next_ordinal: u32 = 0;

    for &child in children {
        let is_element = matches!(tree.node(child).kind, RawKind::Element { .. });
        if is_element && is_typed(tree, child) {
            typed.push(CapturedTyped {
                ordinal: next_ordinal,
                node: child,
            });
            last_typed = Some(next_ordinal);
            // Saturation is unreachable under the DM-REQ-19 node ceiling
            // (max_nodes defaults far below u32::MAX); kept total anyway.
            next_ordinal = next_ordinal.saturating_add(1);
        } else {
            let anchor = match last_typed {
                Some(k) => Anchor::AfterTyped(k),
                None => Anchor::AtStart,
            };
            bag.push(anchor, tree.bytes(tree.node(child).span).to_vec());
        }
    }

    CapturedChildren { typed, bag }
}
