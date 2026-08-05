//! Raw-XML plumbing for the `p:timing` subtree.
//!
//! SPEC-08's own "Error handling, security, performance" section: "No new
//! parsing surface beyond the already-hardened XML layer." A
//! `LiftedPart::root_unknown`/`csld_unknown` bag entry (`p:timing` among
//! them) is exactly raw bytes today — nothing in `xenon-model`'s own typed
//! tree lifts it (SPEC-01 B.5 capture keeps it there verbatim) — so this
//! module re-parses one bag entry's bytes through the same SEC-REQ-2-
//! hardened front door (`xenon_model::tree::RawTree::parse`, re-exported
//! from `xenon-xml` — see that re-export's own doc comment in
//! `xenon-model/src/tree.rs` for why `xenon-anim`'s ARCH-REQ-1 edge
//! doesn't see `xenon-xml` directly) instead of hand-rolling a second,
//! un-hardened scanner.
//!
//! **Namespace handling, stated plainly**: the extracted `<p:timing>…
//! </p:timing>` byte span is re-parsed on its own, outside the document
//! that declared `xmlns:p` on some ancestor element, so nothing here ever
//! resolves a real namespace URI — every accessor below matches elements/
//! attributes by *local* name only (the part after any `prefix:`), the
//! same posture `xenon_core::presentation`'s own `local_tag` helper
//! already takes for an analogous "prefix-agnostic is enough for this
//! narrow, well-known subtree" reason. `RawTree::parse` itself never
//! resolves namespaces either (SPEC-02: "namespace decls verbatim", raw
//! events, not namespace-aware ones) — this is not a weaker reading than
//! the rest of the engine already relies on, it is the identical one.

use xenon_model::tree::{attr_value, RawKind, RawTree, UnknownBag, XmlLimits};

/// Strip any `prefix:` before an XML name (see this module's own doc
/// comment for why local-name-only matching is this module's posture).
pub fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

/// Locate the first `UnknownBag` entry whose root element's local name is
/// `local` (e.g. `b"timing"`), re-parsed through the SEC-REQ-2-hardened
/// front door.
///
/// Non-matching / non-element entries (whitespace text nodes between
/// sibling elements, comments, `p:clrMapOvr`, `p:extLst`, …) are skipped
/// silently: re-parsing a bare text/whitespace span as a standalone
/// document fails with "no root element" (`RawTree::parse`'s own
/// contract), which this function treats identically to "not a match",
/// never as a diagnosable anomaly — most `UnknownBag` entries are
/// expected not to be the element being searched for.
///
/// `None` when no entry matches at all — the caller's own "no `p:timing`"
/// / "empty `p:timing`" edge case (spec08.tex's own edge-case table:
/// "Empty p:timing -> IR with no nodes; no diagnostics").
#[must_use]
pub fn find_element_bytes<'b>(
    bag: &'b UnknownBag,
    local: &[u8],
    limits: &XmlLimits,
) -> Option<&'b [u8]> {
    for entry in bag.entries() {
        let Ok(tree) = RawTree::parse(&entry.bytes, limits) else {
            continue;
        };
        if let RawKind::Element { name, .. } = &tree.root().kind {
            if local_name(name) == local {
                return Some(&entry.bytes);
            }
        }
    }
    None
}

/// Every direct **element** child of `idx` (text/comment/PI/etc. children
/// excluded), in document order.
#[must_use]
pub fn element_children(tree: &RawTree, idx: usize) -> Vec<usize> {
    match &tree.node(idx).kind {
        RawKind::Element { children, .. } => children
            .iter()
            .copied()
            .filter(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
            .collect(),
        _ => Vec::new(),
    }
}

/// The first direct element child of `idx` whose local name is `local`.
#[must_use]
pub fn find_child(tree: &RawTree, idx: usize, local: &[u8]) -> Option<usize> {
    element_children(tree, idx).into_iter().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

/// Every direct element child of `idx` whose local name is `local`, in
/// document order — [`find_child`]'s plural counterpart, for the
/// condition-list elements (`p:stCondLst`/`p:prevCondLst`/`p:nextCondLst`)
/// whose own `p:cond` children form an OR-list: OOXML fires the owning
/// node's start the first time *any* listed condition is satisfied, so
/// every entry (not just the first) must be read to normalize the list
/// faithfully (SPEC-08's own "multi-condition OR-lists" scope note).
#[must_use]
pub fn find_children(tree: &RawTree, idx: usize, local: &[u8]) -> Vec<usize> {
    element_children(tree, idx)
        .into_iter()
        .filter(|&c| {
            matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
        })
        .collect()
}

/// `idx`'s own element local name (empty when `idx` isn't an element —
/// never reached by this module's own callers, which only ever hold
/// indices [`element_children`]/[`find_child`] already filtered to
/// elements; kept total rather than panicking, IO-REQ-15 posture).
#[must_use]
pub fn tag_local_name(tree: &RawTree, idx: usize) -> &[u8] {
    match &tree.node(idx).kind {
        RawKind::Element { name, .. } => local_name(name),
        _ => b"",
    }
}

/// `idx`'s own attribute value, matched by local name and decoded through
/// [`attr_value`] (entity refs unescaped the same way every other mined
/// attribute in this codebase is) — `None` when absent, non-UTF8, or
/// `idx` has no such attribute at all.
#[must_use]
pub fn attr(tree: &RawTree, idx: usize, local: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(idx).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| local_name(&a.name) == local)
        .and_then(|a| attr_value(&a.value_raw).ok())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn parse(xml: &str) -> RawTree {
        RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("test XML parses")
    }

    #[test]
    fn local_name_strips_a_namespace_prefix() {
        assert_eq!(local_name(b"p:cTn"), b"cTn");
        assert_eq!(local_name(b"cTn"), b"cTn", "no prefix -> unchanged");
        assert_eq!(local_name(b"a:xfrm"), b"xfrm");
    }

    #[test]
    fn find_child_matches_by_local_name_only() {
        let tree = parse("<p:par><p:cTn id=\"1\"/><p:other/></p:par>");
        let root = tree.root_index();
        let ctn = find_child(&tree, root, b"cTn").expect("p:cTn found");
        assert_eq!(attr(&tree, ctn, b"id").as_deref(), Some("1"));
    }

    #[test]
    fn find_child_returns_none_when_absent() {
        let tree = parse("<p:par><p:other/></p:par>");
        let root = tree.root_index();
        assert_eq!(find_child(&tree, root, b"cTn"), None);
    }

    /// Structure check: with two same-named children, `find_child` must
    /// return the *first* one in document order, not just "a" match.
    #[test]
    fn find_child_returns_the_first_match_in_document_order() {
        let tree = parse("<p:seq><p:cTn id=\"1\"/><p:cTn id=\"2\"/></p:seq>");
        let root = tree.root_index();
        let first = find_child(&tree, root, b"cTn").expect("found");
        assert_eq!(attr(&tree, first, b"id").as_deref(), Some("1"));
    }

    /// Structure check: `find_children` must return *all* matches, in
    /// document order — not just the first ([`find_child`]'s own job) and
    /// not some other order (e.g. reversed, or sorted).
    #[test]
    fn find_children_returns_every_match_in_document_order() {
        let tree = parse(
            "<p:stCondLst><p:cond delay=\"indefinite\"/><p:other/>\
             <p:cond evt=\"onBegin\"/></p:stCondLst>",
        );
        let root = tree.root_index();
        let conds = find_children(&tree, root, b"cond");
        assert_eq!(conds.len(), 2, "the p:other sibling must not be counted");
        assert_eq!(
            attr(&tree, conds[0], b"delay").as_deref(),
            Some("indefinite")
        );
        assert_eq!(attr(&tree, conds[1], b"evt").as_deref(), Some("onBegin"));
    }

    #[test]
    fn find_children_is_empty_when_no_child_matches() {
        let tree = parse("<p:stCondLst><p:other/></p:stCondLst>");
        let root = tree.root_index();
        assert_eq!(find_children(&tree, root, b"cond"), Vec::new());
    }

    #[test]
    fn attr_decodes_entity_references() {
        let tree = parse("<p:cmd cmd=\"a &amp; b\"/>");
        let root = tree.root_index();
        assert_eq!(attr(&tree, root, b"cmd").as_deref(), Some("a & b"));
    }

    #[test]
    fn attr_returns_none_when_absent() {
        let tree = parse("<p:cTn id=\"1\"/>");
        let root = tree.root_index();
        assert_eq!(attr(&tree, root, b"dur"), None);
    }

    /// Real lift (not a hand-built `UnknownBag`): a `p:clrMapOvr` sibling
    /// (whitespace-adjacent, pretty-printed) sits *before* `p:timing` in
    /// document order — proves the scan finds the right entry among
    /// several candidates, not just "some" element.
    #[test]
    fn find_element_bytes_skips_whitespace_and_other_siblings_to_find_the_real_match() {
        let xml = crate::test_support::slide_xml(
            "",
            "\n  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>\n  \
             <p:timing><p:tnLst/></p:timing>\n",
        );
        let lifted = crate::test_support::lift(&xml);
        let found = find_element_bytes(&lifted.root_unknown, b"timing", &XmlLimits::default())
            .expect("p:timing entry found");
        assert_eq!(found, b"<p:timing><p:tnLst/></p:timing>");
    }

    #[test]
    fn find_element_bytes_is_none_when_no_entry_matches() {
        let xml =
            crate::test_support::slide_xml("", "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>");
        let lifted = crate::test_support::lift(&xml);
        assert_eq!(
            find_element_bytes(&lifted.root_unknown, b"timing", &XmlLimits::default()),
            None
        );
    }
}
