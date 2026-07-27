//! UnknownBag capture suite (SPEC-03 IO-REQ-7/25; App K B.5/B.47 capture
//! side): `capture_children` walks one element's children in document
//! order, hands the model's typed children their parse-time ordinals, and
//! records everything else (unknown elements, text runs, comments, refs)
//! in an `UnknownBag` with the B.47 anchors — `AtStart` when no typed
//! sibling precedes, `AfterTyped(k)` after the typed sibling with ordinal
//! `k`. The bag stores materialized `RawTree::bytes(span)` copies.
//!
//! Headline pin: capture is `emit_children`'s inverse on an unedited
//! element — capture then emit reproduces the content region byte-for-byte
//! across every element of every checked-in 00_smoke part source, under
//! all-typed / none-typed / alternating projections (the emit suite's twin
//! driven by the real capture producer instead of hand-built anchors).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::capture::{capture_children, CapturedChildren};
use xenon_xml::emit::{emit_children, Anchor, RawTypedChild};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

fn parse(bytes: &[u8]) -> RawTree {
    RawTree::parse(bytes, &XmlLimits::default()).expect("test XML parses")
}

/// Local name of an element node (prefix stripped), or None for non-elements.
fn local_name(tree: &RawTree, idx: usize) -> Option<Vec<u8>> {
    match &tree.node(idx).kind {
        RawKind::Element { name, .. } => {
            let name = name.as_slice();
            let local = match name.iter().position(|&b| b == b':') {
                Some(colon) => &name[colon + 1..],
                None => name,
            };
            Some(local.to_vec())
        }
        _ => None,
    }
}

/// The element's content region: the bytes between start tag and end tag
/// (empty for the self-closing form) — what capture + emit must reproduce.
fn content_region(tree: &RawTree, idx: usize) -> &[u8] {
    match &tree.node(idx).kind {
        RawKind::Element {
            start_tag,
            end_tag: Some(end),
            ..
        } => &tree.src()[start_tag.end..end.start],
        _ => &[],
    }
}

/// Round-trip helper: capture with the predicate, rebuild the typed stream
/// as verbatim span bytes, emit, and hand back the bytes.
fn capture_then_emit(
    tree: &RawTree,
    element: usize,
    mut is_typed: impl FnMut(&RawTree, usize) -> bool,
) -> Vec<u8> {
    let CapturedChildren { typed, bag } = capture_children(tree, element, &mut is_typed);
    let typed: Vec<RawTypedChild> = typed
        .iter()
        .map(|t| RawTypedChild {
            ordinal: Some(t.ordinal),
            bytes: tree.bytes(tree.node(t.node).span).to_vec(),
        })
        .collect();
    let mut out = Vec::new();
    emit_children(&mut out, &typed, &bag);
    out
}

#[test]
fn typed_children_get_document_order_ordinals() {
    let tree = parse(b"<r><a/><x/><b/><c/></r>");
    let typed_names: &[&[u8]] = &[b"a", b"b", b"c"];
    let got = capture_children(&tree, tree.root_index(), &mut |t, i| {
        local_name(t, i).is_some_and(|n| typed_names.contains(&n.as_slice()))
    });
    let ordinals: Vec<u32> = got.typed.iter().map(|t| t.ordinal).collect();
    assert_eq!(
        ordinals,
        vec![0, 1, 2],
        "ordinals count typed siblings only"
    );
    let names: Vec<Vec<u8>> = got
        .typed
        .iter()
        .map(|t| local_name(&tree, t.node).expect("typed nodes are elements"))
        .collect();
    assert_eq!(names, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    // <x/> is the one unknown child.
    assert_eq!(got.bag.len(), 1);
    assert_eq!(got.bag.entries()[0].bytes, b"<x/>");
}

#[test]
fn unknown_before_any_typed_sibling_anchors_at_start() {
    // B.5: anchors record "(ordinal of preceding known sibling, or 0)" —
    // AtStart is the "or 0" case.
    let tree = parse(b"<r><u/><a/></r>");
    let got = capture_children(&tree, tree.root_index(), &mut |t, i| {
        local_name(t, i).as_deref() == Some(b"a")
    });
    assert_eq!(got.bag.len(), 1);
    assert_eq!(got.bag.entries()[0].anchor, Anchor::AtStart);
    assert_eq!(got.bag.entries()[0].bytes, b"<u/>");
}

#[test]
fn unknown_anchors_after_its_nearest_preceding_typed_sibling() {
    let tree = parse(b"<r><a/><u/><b/><v/></r>");
    let got = capture_children(&tree, tree.root_index(), &mut |t, i| {
        matches!(local_name(t, i).as_deref(), Some(b"a") | Some(b"b"))
    });
    let anchors: Vec<Anchor> = got.bag.entries().iter().map(|e| e.anchor).collect();
    assert_eq!(anchors, vec![Anchor::AfterTyped(0), Anchor::AfterTyped(1)]);
}

#[test]
fn non_element_children_are_captured_as_unknown() {
    // Whitespace runs, comments, and refs between typed siblings are
    // unknown children too — that is what makes capture+emit byte-exact
    // on pretty-printed wild parts (IO-REQ-25: no normalization).
    let tree = parse(b"<r>\n  <a/><!-- c -->&amp;<a/>\n</r>");
    let got = capture_children(&tree, tree.root_index(), &mut |t, i| {
        local_name(t, i).as_deref() == Some(b"a")
    });
    assert_eq!(got.typed.len(), 2);
    let bag_bytes: Vec<&[u8]> = got
        .bag
        .entries()
        .iter()
        .map(|e| e.bytes.as_slice())
        .collect();
    assert_eq!(
        bag_bytes,
        vec![
            b"\n  ".as_slice(),
            b"<!-- c -->".as_slice(),
            b"&amp;".as_slice(),
            b"\n".as_slice(),
        ]
    );
    let anchors: Vec<Anchor> = got.bag.entries().iter().map(|e| e.anchor).collect();
    assert_eq!(
        anchors,
        vec![
            Anchor::AtStart,
            Anchor::AfterTyped(0),
            Anchor::AfterTyped(0),
            Anchor::AfterTyped(1),
        ]
    );
}

#[test]
fn capture_then_emit_reproduces_the_content_region() {
    let src = b"<r>lead<a x=\"1\"/><u/>mid<b/><!--tail--></r>";
    let tree = parse(src);
    let out = capture_then_emit(&tree, tree.root_index(), |t, i| {
        matches!(local_name(t, i).as_deref(), Some(b"a") | Some(b"b"))
    });
    assert_eq!(out, content_region(&tree, tree.root_index()));
}

#[test]
fn capture_on_a_non_element_node_is_total_and_empty() {
    // IO-REQ-15 posture: total function, no panic path. Text node index.
    let tree = parse(b"<r>text</r>");
    let text_idx = match &tree.root().kind {
        RawKind::Element { children, .. } => children[0],
        _ => unreachable!("root is an element"),
    };
    let got = capture_children(&tree, text_idx, &mut |_, _| true);
    assert!(got.typed.is_empty());
    assert!(got.bag.is_empty());
}

#[test]
fn empty_form_element_captures_nothing() {
    let tree = parse(b"<r><a/></r>");
    let a_idx = match &tree.root().kind {
        RawKind::Element { children, .. } => children[0],
        _ => unreachable!("root is an element"),
    };
    let got = capture_children(&tree, a_idx, &mut |_, _| true);
    assert!(got.typed.is_empty());
    assert!(got.bag.is_empty());
}

fn fixture_src_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
}

fn walk_files(dir: &PathBuf, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read fixture-src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            walk_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn capture_emit_identity_across_all_smoke_part_sources() {
    // The emit suite's identity property, this time with capture as the
    // anchor producer: for every element of every checked-in 00_smoke part
    // source, capture + emit reproduces the content region byte-for-byte
    // under three projections (all elements typed / none / alternating).
    let mut files = Vec::new();
    walk_files(&fixture_src_root(), &mut files);
    files.sort();
    assert!(!files.is_empty(), "fixture sources exist");

    let mut elements_checked = 0u64;
    for path in files {
        let bytes = fs::read(&path).expect("read part source");
        let tree = RawTree::parse(&bytes, &XmlLimits::default()).expect("part source parses");
        for idx in 0..tree.len() {
            if !matches!(tree.node(idx).kind, RawKind::Element { .. }) {
                continue;
            }
            let expected = content_region(&tree, idx);
            // Projection 1: every element child is typed.
            let all = capture_then_emit(&tree, idx, |t, i| {
                matches!(t.node(i).kind, RawKind::Element { .. })
            });
            assert_eq!(all, expected, "all-typed identity: {}", path.display());
            // Projection 2: nothing is typed (everything unknown).
            let none = capture_then_emit(&tree, idx, |_, _| false);
            assert_eq!(none, expected, "none-typed identity: {}", path.display());
            // Projection 3: alternating element children.
            let mut flip = false;
            let alt = capture_then_emit(&tree, idx, |t, i| {
                if matches!(t.node(i).kind, RawKind::Element { .. }) {
                    flip = !flip;
                    flip
                } else {
                    false
                }
            });
            assert_eq!(alt, expected, "alternating identity: {}", path.display());
            elements_checked += 1;
        }
    }
    assert!(elements_checked > 100, "the sweep covered real content");
}
