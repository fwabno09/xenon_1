//! `emit_children` suite (App K B.5 normative merge + B.47 recipe detail;
//! SPEC-03 IO-REQ-7 amended; SPEC-02 crate reference: "home of
//! emit_children (anchor merge) --- shared by every part writer so fidelity
//! rules live once").
//!
//! Pins, in order: the three anchor kinds' flush points (B.47's algorithm
//! sentence), the anchor-degradation projection ("a deleted sibling's
//! dependents re-anchor to the nearest surviving predecessor -- at emit
//! time"), the pinned tail order ("flush AtEnd then any entries whose
//! anchor index exceeds the surviving typed count"), the headline B.47
//! property ("re-adding the sibling restores original positions"), the
//! B.5 recursion rule ("emit_typed recurses, same rule"), and byte-exact
//! emit identity across every element of every checked-in 00_smoke part
//! source under three typed/unknown projections.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_xml::emit::{emit_children, Anchor, RawTypedChild, TypedChild, UnknownBag};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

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

/// Typed child for the position-pinning tests: single-letter identity.
fn typed(ordinal: u32, byte: u8) -> RawTypedChild {
    RawTypedChild {
        ordinal: Some(ordinal),
        bytes: vec![byte],
    }
}

/// A typed child created by mutation: no recorded ordinal (B.47: anchors
/// reference *serialized identities*; new nodes never attract one).
fn new_child(byte: u8) -> RawTypedChild {
    RawTypedChild {
        ordinal: None,
        bytes: vec![byte],
    }
}

fn emit_to_string(typed: &[RawTypedChild], bag: &UnknownBag) -> String {
    let mut out = Vec::new();
    emit_children(&mut out, typed, bag);
    String::from_utf8(out).expect("test bytes are ASCII")
}

#[test]
fn at_start_entries_flush_before_child_zero_in_recorded_order() {
    // B.47: "before child 0, flush AtStart entries in recorded order".
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AtStart, b"u".to_vec());
    bag.push(Anchor::AtStart, b"v".to_vec());
    assert_eq!(emit_to_string(&[typed(0, b'A')], &bag), "uvA");
}

#[test]
fn entries_flush_immediately_after_their_anchor_child() {
    // B.47: "after emitting typed child i, flush entries anchored
    // AfterTyped(i)" -- between i and its successor, not at the end.
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AfterTyped(0), b"u".to_vec());
    bag.push(Anchor::AfterTyped(0), b"v".to_vec());
    bag.push(Anchor::AfterTyped(1), b"w".to_vec());
    let children = [typed(0, b'A'), typed(1, b'B'), typed(2, b'C')];
    assert_eq!(emit_to_string(&children, &bag), "AuvBwC");
}

#[test]
fn at_end_entries_flush_after_the_last_typed_child() {
    // AfterTyped(last) is NOT AtEnd: the loop flushes it after child
    // `last`, and AtEnd entries follow ("after the last, flush AtEnd").
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AtEnd, b"z".to_vec());
    bag.push(Anchor::AfterTyped(1), b"u".to_vec());
    let children = [typed(0, b'A'), typed(1, b'B')];
    assert_eq!(emit_to_string(&children, &bag), "ABuz");
}

#[test]
fn deleted_middle_anchor_degrades_to_nearest_surviving_predecessor() {
    // B.47 parenthetical: "a deleted sibling's dependents re-anchor to the
    // nearest surviving predecessor -- at emit time, so the model never
    // rewrites recorded anchors; degradation is a projection".
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AfterTyped(1), b"u".to_vec());
    // B (ordinal 1) deleted: u lands after A (ordinal 0), before C.
    let survivors = [typed(0, b'A'), typed(2, b'C')];
    assert_eq!(emit_to_string(&survivors, &bag), "AuC");
}

#[test]
fn readding_a_deleted_sibling_restores_original_positions() {
    // THE pinned B.47 property, verbatim: "re-adding the sibling restores
    // original positions". Baseline, delete B, re-add B: bytes must match
    // the baseline exactly because anchors were never rewritten.
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AtStart, b"s".to_vec());
    bag.push(Anchor::AfterTyped(0), b"u".to_vec());
    bag.push(Anchor::AfterTyped(1), b"v".to_vec());
    bag.push(Anchor::AfterTyped(2), b"w".to_vec());
    bag.push(Anchor::AtEnd, b"z".to_vec());

    let all = [typed(0, b'A'), typed(1, b'B'), typed(2, b'C')];
    let baseline = emit_to_string(&all, &bag);
    assert_eq!(baseline, "sAuBvCwz");

    let without_b = [typed(0, b'A'), typed(2, b'C')];
    assert_eq!(
        emit_to_string(&without_b, &bag),
        "sAuvCwz",
        "with B deleted, v re-anchors after A (projection, not rewrite)"
    );

    let restored = [typed(0, b'A'), typed(1, b'B'), typed(2, b'C')];
    assert_eq!(emit_to_string(&restored, &bag), baseline);
}

#[test]
fn deleted_trailing_anchor_flushes_after_at_end_entries() {
    // B.47 pinned tail order: "after the last, flush AtEnd then any
    // entries whose anchor index exceeds the surviving typed count".
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AfterTyped(1), b"u".to_vec());
    bag.push(Anchor::AtEnd, b"z".to_vec());

    let all = [typed(0, b'A'), typed(1, b'B')];
    assert_eq!(emit_to_string(&all, &bag), "ABuz");

    // Delete B: u's anchor now exceeds every surviving ordinal, so it
    // flushes AFTER the AtEnd entries -- and re-adding B restores "ABuz".
    let survivors = [typed(0, b'A')];
    assert_eq!(emit_to_string(&survivors, &bag), "Azu");
    assert_eq!(emit_to_string(&all, &bag), "ABuz");
}

#[test]
fn anchor_with_no_surviving_predecessor_degrades_to_start() {
    // Nearest surviving predecessor of a deleted FIRST sibling is the
    // container start: the entry joins the start flush point (after the
    // recorded AtStart entries -- projection joins the point, recorded
    // order governs within it; AtStart was recorded first here).
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AtStart, b"s".to_vec());
    bag.push(Anchor::AfterTyped(0), b"u".to_vec());

    let all = [typed(0, b'A'), typed(1, b'B')];
    assert_eq!(emit_to_string(&all, &bag), "sAuB");

    let survivors = [typed(1, b'B')];
    assert_eq!(emit_to_string(&survivors, &bag), "suB");
    assert_eq!(emit_to_string(&all, &bag), "sAuB");
}

#[test]
fn all_children_unknown_emits_bag_verbatim_in_recorded_order() {
    // B.5's zero-typed corner: the loop never runs; the bag alone must
    // reproduce the content region (the all-unknown parse projection).
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AtStart, b"a".to_vec());
    bag.push(Anchor::AtStart, b"b".to_vec());
    bag.push(Anchor::AtEnd, b"z".to_vec());
    assert_eq!(emit_to_string(&[], &bag), "abz");
}

#[test]
fn merge_is_total_on_orphan_and_duplicate_identities() {
    // Totality posture (IO-REQ-15 / no-panic lib rule): anchors to
    // ordinals that never existed land past the AtEnd entries (the B.47
    // tail bucket); duplicate ordinals (a model-invariant violation) stay
    // deterministic -- first occurrence in model order wins. No panics.
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AfterTyped(7_000_000), b"x".to_vec());
    bag.push(Anchor::AtEnd, b"z".to_vec());
    bag.push(Anchor::AfterTyped(0), b"u".to_vec());
    let dup = [typed(0, b'A'), typed(0, b'B')];
    assert_eq!(emit_to_string(&dup, &bag), "AuBzx");
    assert_eq!(emit_to_string(&[], &bag), "zxu");
}

#[test]
fn new_children_never_attract_flushes() {
    // Mutation-created children carry no recorded ordinal: entries stick
    // to their anchor child (before an inserted new sibling), AtEnd stays
    // after ALL typed children including appended ones, and the past-end
    // bucket stays last.
    let mut bag = UnknownBag::new();
    bag.push(Anchor::AfterTyped(0), b"u".to_vec());
    bag.push(Anchor::AtEnd, b"z".to_vec());
    bag.push(Anchor::AfterTyped(9), b"x".to_vec());
    let children = [
        typed(0, b'A'),
        new_child(b'N'),
        typed(1, b'B'),
        new_child(b'M'),
    ];
    assert_eq!(emit_to_string(&children, &bag), "AuNBMzx");
}

/// A recursive element for the B.5 "recurses, same rule" pin: emitting a
/// typed child may itself run `emit_children` over its own typed/bag pair.
struct Element {
    ordinal: Option<u32>,
    open: &'static str,
    close: &'static str,
    children: Vec<Element>,
    bag: UnknownBag,
}

impl TypedChild for Element {
    fn ordinal(&self) -> Option<u32> {
        self.ordinal
    }
    fn emit_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(self.open.as_bytes());
        emit_children(out, &self.children, &self.bag);
        out.extend_from_slice(self.close.as_bytes());
    }
}

#[test]
fn emit_typed_recurses_same_rule() {
    let mut inner_bag = UnknownBag::new();
    inner_bag.push(Anchor::AtStart, b"<!--k-->".to_vec());
    let inner = Element {
        ordinal: Some(0),
        open: "<b>",
        close: "</b>",
        children: Vec::new(),
        bag: inner_bag,
    };
    let mut outer_bag = UnknownBag::new();
    outer_bag.push(Anchor::AfterTyped(0), b"<u/>".to_vec());
    let root = Element {
        ordinal: None,
        open: "<a>",
        close: "</a>",
        children: vec![inner],
        bag: outer_bag,
    };
    let mut out = Vec::new();
    root.emit_into(&mut out);
    assert_eq!(out, b"<a><b><!--k--></b><u/></a>");
}

/// Split an element's children into (typed, bag) per `pick_typed`, walking
/// document order and assigning typed ordinals / anchors exactly the way
/// the parse-side capture will (B.5: "anchors record: (ordinal of
/// preceding known sibling, or 0)").
fn project(
    tree: &RawTree,
    children: &[usize],
    mut pick_typed: impl FnMut(usize) -> bool,
) -> (Vec<RawTypedChild>, UnknownBag) {
    let mut typed_children = Vec::new();
    let mut bag = UnknownBag::new();
    let mut typed_count: u32 = 0;
    for (pos, &child) in children.iter().enumerate() {
        let bytes = tree.bytes(tree.node(child).span).to_vec();
        if pick_typed(pos) {
            typed_children.push(RawTypedChild {
                ordinal: Some(typed_count),
                bytes,
            });
            typed_count += 1;
        } else if typed_count == 0 {
            bag.push(Anchor::AtStart, bytes);
        } else {
            bag.push(Anchor::AfterTyped(typed_count - 1), bytes);
        }
    }
    (typed_children, bag)
}

#[test]
fn every_00_smoke_element_reemits_byte_identical_under_three_projections() {
    // The iteration-goal identity: for every element of every checked-in
    // 00_smoke part source, emit_children over (typed, bag) projections of
    // its children must reproduce the content region [start_tag.end,
    // end_tag.start) byte-for-byte -- all-typed, all-unknown, and
    // alternating splits alike. This is the emit-side twin of the rawtree
    // splice-identity suite (same spans, other direction).
    let mut files = Vec::new();
    walk_files(&fixture_src_root(), &mut files);
    assert!(
        files.len() >= 48,
        "expected the 00_smoke part sources, found {}",
        files.len()
    );
    let limits = XmlLimits::default();
    let mut elements_checked = 0u32;
    for f in files {
        let bytes = fs::read(&f).expect("read part source");
        let tree = RawTree::parse(&bytes, &limits)
            .unwrap_or_else(|e| panic!("parse {}: {e:?}", f.display()));
        for idx in 0..tree.len() {
            let RawKind::Element {
                start_tag,
                end_tag: Some(end_tag),
                children,
                ..
            } = &tree.node(idx).kind
            else {
                continue;
            };
            let inner = &tree.src()[start_tag.end..end_tag.start];
            for (label, picker) in [
                ("all-typed", 0usize),
                ("all-unknown", 1),
                ("alternating", 2),
            ] {
                let (typed_children, bag) = project(&tree, children, |pos| match picker {
                    0 => true,
                    1 => false,
                    _ => pos % 2 == 0,
                });
                let mut out = Vec::new();
                emit_children(&mut out, &typed_children, &bag);
                assert_eq!(
                    out,
                    inner,
                    "{}: element #{idx} {label} projection must re-emit its \
                     content region byte-for-byte",
                    f.display()
                );
            }
            elements_checked += 1;
        }
    }
    assert!(
        elements_checked >= 48,
        "identity property must exercise a real element population, \
         checked {elements_checked}"
    );
}
