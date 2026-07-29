//! `LiftedPresentation` suite (SPEC-01 §4 field table's
//! `Presentation.slide_size`/`Presentation.slide_ids` rows; App K B.3's
//! `p:presentation -> Presentation` read-subset row).
//!
//! Real found/committed 00_smoke fixtures only — no hand-built XML —
//! following the same "prove it on a real corpus file, not a synthetic
//! string" posture `lift_p0.rs`/`model_index.rs` already established.
//! Exact expected values below (`sldSz` 12192000x6858000; three-slides.pptx's
//! `id`/`r:id` sequence 256/rId2, 257/rId3, 258/rId4) were read directly out
//! of `tools/fixture-src/00_smoke/{minimal,one-title,three-slides,
//! ascii-text}/ppt/presentation.xml` before writing these assertions, not
//! guessed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::lift::lift_presentation;
use xenon_model::package::Package;
use xenon_model::tree::SizeEmu;
use xenon_opc::container::OpcLimits;
use xenon_xml::emit::{emit_children, RawTypedChild};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawKind;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn open(name: &str) -> Package {
    let bytes = fs::read(corpus_path(name)).expect("read fixture");
    Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

/// Real presentation-part name + parsed tree for a fixture, resolved via
/// the rel graph exactly the way `xenon_core::presentation` already does
/// (never hardcoded to `/ppt/presentation.xml`, even though every 00_smoke
/// fixture happens to use that name).
fn presentation_tree(package: &Package) -> (String, &xenon_xml::rawtree::RawTree) {
    let office_doc = package
        .rel_graph()
        .office_document()
        .expect("officeDocument rel present");
    let name = office_doc
        .navigable_target()
        .expect("officeDocument target navigable")
        .to_string();
    let part = package.part(&name).expect("officeDocument part exists");
    let tree = part.xml(&XmlLimits::default()).expect("part parses");
    (name, tree)
}

#[test]
fn minimal_fixture_lifts_sldsz_and_one_sldid() {
    let package = open("minimal.pptx");
    let (name, tree) = presentation_tree(&package);
    let mut diags = Vec::new();
    let lifted =
        lift_presentation(tree, &name, &mut diags).expect("root is a real p:presentation element");

    assert_eq!(
        lifted.slide_size,
        Some(SizeEmu {
            cx: 12_192_000,
            cy: 6_858_000
        })
    );
    assert_eq!(lifted.slide_ids.len(), 1);
    assert_eq!(lifted.slide_ids[0].id, Some(256));
    assert_eq!(lifted.slide_ids[0].r_id.as_deref(), Some("rId2"));
    assert_eq!(lifted.slide_ids[0].at.ordinal, 0);
    assert!(diags.is_empty(), "no anomalies expected: {diags:?}");
}

#[test]
fn one_title_fixture_lifts_the_same_single_sldid_shape() {
    // A second, independent single-slide fixture — rules out a coincidence
    // specific to minimal.pptx's own numbering (the same "two independent
    // fixtures" discipline `xenon_core::presentation`'s own tests use).
    let package = open("one-title.pptx");
    let (name, tree) = presentation_tree(&package);
    let mut diags = Vec::new();
    let lifted = lift_presentation(tree, &name, &mut diags).expect("lifts");

    assert_eq!(lifted.slide_ids.len(), 1);
    assert_eq!(lifted.slide_ids[0].id, Some(256));
    assert_eq!(lifted.slide_ids[0].r_id.as_deref(), Some("rId2"));
    assert!(diags.is_empty());
}

#[test]
fn three_slides_fixture_lifts_all_three_sldid_entries_in_document_order() {
    let package = open("three-slides.pptx");
    let (name, tree) = presentation_tree(&package);
    let mut diags = Vec::new();
    let lifted = lift_presentation(tree, &name, &mut diags).expect("lifts");

    assert_eq!(
        lifted.slide_size,
        Some(SizeEmu {
            cx: 12_192_000,
            cy: 6_858_000
        })
    );
    assert_eq!(lifted.slide_ids.len(), 3);
    let expect = [(256u32, "rId2"), (257, "rId3"), (258, "rId4")];
    for (i, (id, rid)) in expect.iter().enumerate() {
        assert_eq!(lifted.slide_ids[i].id, Some(*id), "entry {i}");
        assert_eq!(lifted.slide_ids[i].r_id.as_deref(), Some(*rid), "entry {i}");
        assert_eq!(
            lifted.slide_ids[i].at.ordinal, i as u32,
            "entry {i} ordinal"
        );
    }
    assert!(diags.is_empty(), "no anomalies expected: {diags:?}");
}

/// The element's content region (between start and end tag; empty for the
/// self-closing form) — what typed children + bag must reproduce. The
/// exact same technique `lift_p0.rs`'s own headline capture+emit identity
/// check uses.
fn content_region(tree: &xenon_xml::rawtree::RawTree, idx: usize) -> &[u8] {
    match &tree.node(idx).kind {
        RawKind::Element {
            start_tag,
            end_tag: Some(end),
            ..
        } => &tree.src()[start_tag.end..end.start],
        _ => &[],
    }
}

#[test]
fn sldsz_and_sldidlst_stay_wholesale_in_the_root_bag_too() {
    // `LiftedPresentation`'s own doc comment states neither `p:sldSz` nor
    // `p:sldIdLst` is claimed/excluded from `unknown` despite being mined
    // — assert that directly, via the same capture+emit byte-identity
    // invariant `lift_p0.rs`'s own headline suite pins: since nothing at
    // all is claimed at this level (empty typed slice), re-emitting just
    // the bag must reproduce the *entire* root content region byte-for-
    // byte, including `p:sldSz`/`p:sldIdLst` themselves — not merely "at
    // least the real element count" (whitespace text nodes between
    // pretty-printed siblings are real, legitimate bag entries too, so a
    // raw entry-count assertion would be testing this fixture's own
    // formatting, not the claim this test actually cares about).
    let package = open("three-slides.pptx");
    let (name, tree) = presentation_tree(&package);
    let mut diags = Vec::new();
    let lifted = lift_presentation(tree, &name, &mut diags).expect("lifts");

    let expected = content_region(tree, lifted.root_node);
    let typed: [RawTypedChild; 0] = [];
    let mut got = Vec::new();
    emit_children(&mut got, &typed, &lifted.unknown);
    assert_eq!(
        got, expected,
        "the root bag alone (zero typed children claimed) must reproduce \
         p:presentation's entire content region byte-for-byte"
    );
    // And a concrete, human-checkable sanity floor: the reconstructed
    // bytes really do still contain the two mined-from elements verbatim,
    // proving they were not silently dropped on the way to being "just
    // bag bytes".
    let got_str = String::from_utf8(got).expect("fixture XML is UTF-8");
    assert!(
        got_str.contains("<p:sldSz"),
        "p:sldSz missing from bag bytes"
    );
    assert!(
        got_str.contains("<p:sldIdLst"),
        "p:sldIdLst missing from bag bytes"
    );
}

#[test]
fn non_presentation_part_returns_none_not_a_panic() {
    // A real slide part's root is `p:sld`, not `p:presentation` — the
    // "wrong kind of part" signal must be a clean `None`, the same
    // contract `lift_part` gives for a part missing `p:cSld`/`p:spTree`.
    let package = open("three-slides.pptx");
    let part = package
        .part("/ppt/slides/slide1.xml")
        .expect("slide1 part exists");
    let tree = part.xml(&XmlLimits::default()).expect("slide1 parses");
    let mut diags: Vec<Diagnostic> = Vec::new();
    assert!(lift_presentation(tree, "/ppt/slides/slide1.xml", &mut diags).is_none());
    assert!(diags.is_empty());
}
