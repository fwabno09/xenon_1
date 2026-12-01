//! Raw bytes and typed children: the small pieces every splice is built
//! from.

use crate::tree::ChildRef;
use xenon_xml::emit::{emit_children, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree};

/// One original child's exact source bytes, materialized (the same
/// `tree.bytes(tree.node(node).span)` recipe [`crate::capture::capture_children`]
/// uses for `UnknownBag` entries — applied here to *typed* siblings we are
/// not touching).
pub(super) fn raw_bytes(tree: &RawTree, node: usize) -> Vec<u8> {
    tree.bytes(tree.node(node).span).to_vec()
}

/// An untouched typed sibling, wrapped verbatim at its recorded ordinal.
pub(super) fn raw_typed(tree: &RawTree, at: ChildRef) -> RawTypedChild {
    RawTypedChild {
        ordinal: Some(at.ordinal),
        bytes: raw_bytes(tree, at.node),
    }
}

/// Wrap freshly-merged content bytes between one element's own original
/// start/end tag bytes, verbatim (IO-REQ-25/IO-REQ-7: no ancestor's own
/// attributes are ever touched by this module).
///
/// Every call site in this module always hands non-empty `content` (the
/// edit path always continues through every element it wraps), so the one
/// real case this function must handle is the source element having been
/// authored in **self-closing form** (`<a:rPr sz="1800"/>`, `empty_form`)
/// with nothing to hold new content between — this is exactly the
/// "run had no `a:rPr` children at all" shape of the "color: None, insert
/// fresh" case. XML well-formedness guarantees a self-closing tag's own
/// span ends literally `/>`; converting to expanded form is stripping
/// those two bytes, appending `>`, the new content, then a synthesized
/// `</name>` using the element's own original name bytes (prefix
/// included, so a non-default namespace prefix round-trips exactly).
pub(super) fn wrap_element(tree: &RawTree, elem_node: usize, content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (every caller passes a `ChildRef.node`/`LiftedPart`
        // field that lift_part only ever populates with element indices),
        // but total rather than panicking either way (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(content.len() + 32);
    if *empty_form {
        let open = tree.bytes(*start_tag);
        let cut = open.len().saturating_sub(2);
        out.extend_from_slice(&open[..cut]);
        out.push(b'>');
        out.extend_from_slice(content);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes(*start_tag));
        out.extend_from_slice(content);
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*start_tag)));
    }
    out
}

/// Build one element's content-region bytes: the assembled typed slice
/// merged against its already-captured bag (App K B.47 anchor merge).
pub(super) fn merged_content(items: &[RawTypedChild], bag: &UnknownBag) -> Vec<u8> {
    let mut out = Vec::new();
    emit_children(&mut out, items, bag);
    out
}
