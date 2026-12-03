//! `Package::reopen`: the package `Package::open` would return for an
//! edited document, built without reading again what the edit left alone.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use xenon_model::edit::{
    add_slide_and_reserialize, set_shape_transform_and_reserialize_recording, ShapeTransformEdit,
};
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    std::fs::read(path).expect("read fixture")
}

/// Everything a package can be asked, as text: two packages that answer
/// alike are, to every caller, the same package.
fn answers(package: &Package) -> String {
    let parts: Vec<(&str, &[u8])> = package
        .parts()
        .iter()
        .map(|p| (p.name(), p.bytes()))
        .collect();
    format!(
        "{parts:?}\n{:?}\n{:?}\n{:?}\n{:?}\n{:?}",
        package.quarantined(),
        package.content_types(),
        package.rel_graph(),
        package.diagnostics(),
        package.container_notes(),
    )
}

/// `after` reopened from `before` must be `after` opened from nothing.
fn assert_reopens_as_it_opens(before: &[u8], after: &[u8], limits: &OpcLimits) {
    let xml = XmlLimits::default();
    let previous = Package::open(before, &OpcLimits::default(), &xml).expect("opens");
    let opened = Package::open(after, limits, &xml);
    let reopened = Package::reopen(&previous, before, after, limits, &xml);
    match (opened, reopened) {
        (Ok(opened), Ok(reopened)) => {
            assert_eq!(answers(&reopened), answers(&opened));
            assert_eq!(reopened.input_sha256(), "", "not computed until asked for");
            assert_eq!(reopened.fingerprint(after), opened.input_sha256());
            assert_eq!(reopened.input_sha256(), opened.input_sha256());
        }
        (Err(opened), Err(reopened)) => assert_eq!(reopened, opened),
        (opened, reopened) => panic!(
            "one opened and the other did not: {:?} / {:?}",
            opened.map(|_| ()),
            reopened.map(|_| ())
        ),
    }
}

/// The first shape of a slide part, moved: one part rewritten, the rest
/// of the package copied across.
fn with_a_shape_moved(bytes: &[u8], part_name: &str) -> Vec<u8> {
    let package =
        Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let part = package.part(part_name).expect("the slide");
    let mut diags = Vec::new();
    let lifted = lift_part(
        part.xml(&XmlLimits::default()).expect("xml"),
        part_name,
        &mut diags,
    )
    .expect("lifts")
    .expect("a slide");
    let shape = lifted.tree.shapes.first().expect("a shape").id();
    let edit = ShapeTransformEdit {
        off: Some((123_456, 654_321)),
        ..ShapeTransformEdit::default()
    };
    set_shape_transform_and_reserialize_recording(bytes, part_name, shape, edit)
        .expect("moved")
        .0
}

#[test]
fn an_edited_package_reopens_as_it_opens() {
    let limits = OpcLimits::default();
    for name in ["one-title.pptx", "ascii-text.pptx", "anim-media.pptx"] {
        let before = fixture(name);
        let after = with_a_shape_moved(&before, "/ppt/slides/slide1.xml");
        assert_ne!(after, before);
        assert_reopens_as_it_opens(&before, &after, &limits);
        // And again from there: an edit of an edit.
        let again = with_a_shape_moved(&after, "/ppt/slides/slide1.xml");
        assert_reopens_as_it_opens(&after, &again, &limits);
    }
}

#[test]
fn a_package_with_parts_added_reopens_as_it_opens() {
    let before = fixture("three-slides.pptx");
    let (after, _) = add_slide_and_reserialize(&before).expect("a slide added");
    assert_reopens_as_it_opens(&before, &after, &OpcLimits::default());
}

#[test]
fn the_same_bytes_and_unrelated_bytes_both_reopen_as_they_open() {
    let limits = OpcLimits::default();
    let one = fixture("one-title.pptx");
    let other = fixture("anim-media.pptx");
    // Nothing changed: every part is taken over.
    assert_reopens_as_it_opens(&one, &one, &limits);
    // Nothing in common: every part is read.
    assert_reopens_as_it_opens(&one, &other, &limits);
    assert_reopens_as_it_opens(&other, &one, &limits);
}

/// A part the earlier package read under generous limits is not taken
/// over into a package opened under limits that would refuse it.
#[test]
fn reopening_holds_each_part_to_the_limits_it_is_given() {
    let before = fixture("anim-media.pptx");
    let after = with_a_shape_moved(&before, "/ppt/slides/slide1.xml");
    for max_part_bytes in [64_u64, 1_000, 20_000] {
        let tight = OpcLimits {
            max_part_bytes,
            ..OpcLimits::default()
        };
        assert_reopens_as_it_opens(&before, &after, &tight);
    }
    let low_ratio = OpcLimits {
        max_part_ratio: 1,
        ..OpcLimits::default()
    };
    assert_reopens_as_it_opens(&before, &after, &low_ratio);
}

#[test]
fn bytes_that_are_not_a_package_reopen_as_the_same_refusal() {
    let before = fixture("one-title.pptx");
    assert_reopens_as_it_opens(&before, b"not a zip at all", &OpcLimits::default());
    // And an earlier input that is not a package lends nothing.
    let previous = Package::open(&before, &OpcLimits::default(), &XmlLimits::default()).unwrap();
    let reopened = Package::reopen(
        &previous,
        b"garbage",
        &before,
        &OpcLimits::default(),
        &XmlLimits::default(),
    )
    .expect("opens");
    assert_eq!(answers(&reopened), answers(&previous));
}
