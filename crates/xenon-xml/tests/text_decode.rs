//! `element_text` suite: the SPEC-01 TextBody rule that `Run.text` is the
//! decoded XML text content — references resolved (the five built-ins +
//! character refs; the guard already rejected everything else), CDATA
//! literal, no trimming, no normalization. An element with structured
//! children (elements, comments, PIs) has no loss-free text projection and
//! returns a typed error so the caller can keep the bytes opaque instead.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::{element_text, TextError};

fn parse(bytes: &[u8]) -> RawTree {
    RawTree::parse(bytes, &XmlLimits::default()).expect("test XML parses")
}

/// First element child of the root (test helper).
fn first_child(tree: &RawTree) -> usize {
    match &tree.root().kind {
        RawKind::Element { children, .. } => children[0],
        _ => unreachable!("root is an element"),
    }
}

#[test]
fn plain_and_empty_text() {
    let tree = parse(b"<r><t>hello world</t></r>");
    assert_eq!(
        element_text(&tree, first_child(&tree)).unwrap(),
        "hello world"
    );
    let tree = parse(b"<r><t/></r>");
    assert_eq!(element_text(&tree, first_child(&tree)).unwrap(), "");
    let tree = parse(b"<r><t></t></r>");
    assert_eq!(element_text(&tree, first_child(&tree)).unwrap(), "");
}

#[test]
fn references_resolve_whitespace_survives() {
    let tree = parse(b"<r><t>  a&amp;b &#65;&#x42; &lt;tag&gt; </t></r>");
    assert_eq!(
        element_text(&tree, first_child(&tree)).unwrap(),
        "  a&b AB <tag> ",
        "refs resolved, leading/trailing whitespace untouched"
    );
}

#[test]
fn cdata_is_literal() {
    let tree = parse(b"<r><t>pre<![CDATA[a&amp;b<c>]]>post</t></r>");
    assert_eq!(
        element_text(&tree, first_child(&tree)).unwrap(),
        "prea&amp;b<c>post",
        "CDATA content is literal: no reference resolution inside"
    );
}

#[test]
fn structured_children_are_a_typed_error() {
    let tree = parse(b"<r><t>a<!--x-->b</t></r>");
    assert!(matches!(
        element_text(&tree, first_child(&tree)),
        Err(TextError::UnsupportedChild { .. })
    ));
    let tree = parse(b"<r><t>a<i>b</i></t></r>");
    assert!(matches!(
        element_text(&tree, first_child(&tree)),
        Err(TextError::UnsupportedChild { .. })
    ));
    // Non-element target: typed error, no panic (totality).
    let tree = parse(b"<r>text</r>");
    let text_node = first_child(&tree);
    assert!(matches!(
        element_text(&tree, text_node),
        Err(TextError::NotElement)
    ));
}
