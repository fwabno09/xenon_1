//! Real-fixture suite for `xenon_model::edit::add_slide_and_reserialize` --
//! this crate's first primitive that writes a relationships part or a
//! content-types part at all, and the first to touch five package members
//! in one call. Real, checked-in `corpus/00_smoke` fixtures only (the same
//! "prove it on a real corpus file, not a synthetic string" posture
//! `lift_p0.rs`/`model_index.rs`/`lift_presentation.rs` already establish
//! for this crate's own read side), plus a small number of hand-built
//! synthetic packages for the v1-boundary error paths that need a shape no
//! real fixture happens to have (e.g. a `presentation.xml` with no
//! `p:sldIdLst` at all).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{
    add_layout_slide_and_reserialize_recording, add_slide_and_reserialize,
    delete_slide_and_reserialize_recording, EditError, SlideLayoutKind,
};
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// `corpus/00_smoke/{name}` -- the same helper shape
/// `lift_presentation.rs`/`package_read.rs`/`lift_p0.rs` already establish.
fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read fixture {name}: {e}"))
}

fn open(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

// --------------------------------------------------------------- bootstrap

/// The exact claim [`xenon_model::edit::add_slide_and_reserialize`]'s own
/// doc comment makes about its bootstrap: the new slide's own bytes are
/// byte-for-byte identical to `corpus/00_smoke/minimal.pptx`'s own real
/// `ppt/slides/slide1.xml` -- proven here through the PUBLIC API (open,
/// add a slide, re-open, compare against the real fixture's own bytes read
/// independently), not by asserting against a private internal constant,
/// so this test would catch a real end-to-end regression, not just a
/// change to an internal literal.
#[test]
fn new_slide_bytes_match_minimal_pptxs_real_empty_slide_bootstrap_exactly() {
    let minimal = corpus_pptx("minimal.pptx");
    let real_slide1 = open(&minimal)
        .part("/ppt/slides/slide1.xml")
        .expect("minimal.pptx has slide1.xml")
        .bytes()
        .to_vec();

    let three_slides = corpus_pptx("three-slides.pptx");
    let (edited, new_part_name) =
        add_slide_and_reserialize(&three_slides).expect("add_slide must succeed");
    let new_slide_bytes = open(&edited)
        .part(&new_part_name)
        .expect("new slide part present after edit")
        .bytes()
        .to_vec();

    assert_eq!(
        new_slide_bytes, real_slide1,
        "the new slide's own bytes must be byte-for-byte identical to minimal.pptx's own \
         real, checked-in ppt/slides/slide1.xml"
    );
}

// ------------------------------------------------------------ core success

#[test]
fn adds_a_fourth_slide_to_three_slides_pptx_and_returns_its_part_name() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, new_part_name) =
        add_slide_and_reserialize(&original).expect("add_slide must succeed");
    assert_eq!(new_part_name, "/ppt/slides/slide4.xml");

    let after = open(&edited);
    assert!(
        after.part("/ppt/slides/slide4.xml").is_some(),
        "the new part must actually be present in the reassembled package"
    );
    assert!(
        after.part("/ppt/slides/_rels/slide4.xml.rels").is_some(),
        "the new slide's own .rels part must actually be present too"
    );
}

#[test]
fn sldidlst_gains_exactly_one_new_sldid_with_the_next_id_and_a_fresh_rid() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let after = open(&edited);
    let pres_text = String::from_utf8(
        after
            .part("/ppt/presentation.xml")
            .unwrap()
            .bytes()
            .to_vec(),
    )
    .unwrap();

    // three-slides.pptx's own real sldIdLst: 256/rId2, 257/rId3, 258/rId4
    // (ground truth, read directly before writing this assertion -- see
    // xenon_model::edit::add_slide_and_reserialize's own module doc
    // comment). The new entry must mint id=259 (max + 1) and some rId NOT
    // already used by rId1..rId4 (rId1 is the slideMaster's own, per that
    // same real file).
    assert_eq!(
        pres_text.matches("<p:sldId ").count(),
        4,
        "must have exactly 4 p:sldId now"
    );
    assert!(
        pres_text.contains(r#"<p:sldId id="259" r:id="rId5"/>"#),
        "expected a fresh <p:sldId id=\"259\" r:id=\"rId5\"/>, got: {pres_text}"
    );
    // Every original row must still be present, byte for byte.
    assert!(pres_text.contains(r#"<p:sldId id="256" r:id="rId2"/>"#));
    assert!(pres_text.contains(r#"<p:sldId id="257" r:id="rId3"/>"#));
    assert!(pres_text.contains(r#"<p:sldId id="258" r:id="rId4"/>"#));
}

#[test]
fn presentation_rels_gains_exactly_one_new_relationship_targeting_the_new_slide() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let after = open(&edited);
    let rels_text = String::from_utf8(
        after
            .part("/ppt/_rels/presentation.xml.rels")
            .unwrap()
            .bytes()
            .to_vec(),
    )
    .unwrap();

    assert_eq!(
        rels_text.matches("<Relationship ").count(),
        5,
        "1 slideMaster + 4 slides now"
    );
    assert!(rels_text.contains(
        r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide4.xml"/>"#
    ));
}

#[test]
fn content_types_gains_an_override_for_the_new_slide() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let after = open(&edited);
    let ct = after.content_types();
    let resolution = ct.content_type_of("/ppt/slides/slide4.xml");
    assert_eq!(
        resolution.content_type(),
        Some("application/vnd.openxmlformats-officedocument.presentationml.slide+xml")
    );
    // And it must be an Override specifically (not merely falling back to
    // the generic Default Extension="xml" row) -- every real slide part in
    // every corpus/00_smoke fixture gets an explicit Override despite that
    // Default also existing (ground truth read directly, this primitive's
    // own module doc comment).
    assert!(
        ct.overrides()
            .iter()
            .any(|o| o.part_name == "/ppt/slides/slide4.xml"),
        "slide4.xml must have its own explicit Override row, not just fall back to Default"
    );
}

#[test]
fn new_slides_own_rels_file_reuses_slide_1s_own_layout_relationship_verbatim() {
    let original = corpus_pptx("three-slides.pptx");
    let slide1_rels_before = String::from_utf8(
        open(&original)
            .part("/ppt/slides/_rels/slide1.xml.rels")
            .unwrap()
            .bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(slide1_rels_before.contains(r#"Target="../slideLayouts/slideLayout1.xml"#));

    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");
    let after = open(&edited);
    let new_rels_text = String::from_utf8(
        after
            .part("/ppt/slides/_rels/slide4.xml.rels")
            .expect("new slide's own rels part present")
            .bytes()
            .to_vec(),
    )
    .unwrap();

    assert!(
        new_rels_text.contains(
            r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>"#
        ),
        "the new slide's own .rels must reuse slide 1's own real slideLayout relationship \
         verbatim, got: {new_rels_text}"
    );
    assert_eq!(
        new_rels_text.matches("<Relationship ").count(),
        1,
        "the new slide's own rels file must have exactly one relationship"
    );
}

/// The text of `part` in `pptx`.
fn part_text(pptx: &[u8], part: &str) -> String {
    let bytes = open(pptx)
        .part(part)
        .unwrap_or_else(|| panic!("{part} is in the package"))
        .bytes()
        .to_vec();
    String::from_utf8(bytes).expect("XML is UTF-8")
}

/// **A deck with no `slide1.xml` can still be given a slide.** Part names
/// are not an order and a number is never minted twice, so a deck whose
/// first-made slide was deleted has no `slide1.xml` again -- and this
/// primitive, which reads that part by name, refused such a deck for
/// good. It now takes the layout of the first slide in presentation
/// order, which is the slide "slide 1" means to anyone looking.
///
/// The deck is made here the way the viewer makes a new presentation: a
/// slide of another layout is added, and the first-made slide deleted.
#[test]
fn a_deck_without_a_slide1_part_takes_the_layout_of_its_first_slide() {
    const SLIDE_LAYOUT: &str = "relationships/slideLayout\"";
    let layout_of = |pptx: &[u8], rels_part: &str| {
        let rels = part_text(pptx, rels_part);
        let row = rels
            .split("<Relationship ")
            .find(|row| row.contains(SLIDE_LAYOUT))
            .unwrap_or_else(|| panic!("{rels_part} names a layout: {rels}"));
        let target = row.split("Target=\"").nth(1).expect("a target");
        target.split('"').next().expect("its end").to_string()
    };

    let original = corpus_pptx("one-title.pptx");
    let (two, second, _) =
        add_layout_slide_and_reserialize_recording(&original, SlideLayoutKind::TwoColumns, None)
            .expect("a two-column slide is added");
    assert_eq!(second, "/ppt/slides/slide2.xml");
    let first_layout = layout_of(&two, "/ppt/slides/_rels/slide1.xml.rels");
    let second_layout = layout_of(&two, "/ppt/slides/_rels/slide2.xml.rels");
    assert_ne!(
        first_layout, second_layout,
        "the two slides are of different layouts, so the test can tell them apart"
    );
    // While `slide1.xml` is there, it is the one read, as it always was.
    let (with_first, third) = add_slide_and_reserialize(&two).expect("a slide is added");
    assert_eq!(
        layout_of(
            &with_first,
            &third
                .replace("/slides/", "/slides/_rels/")
                .replace(".xml", ".xml.rels")
        ),
        first_layout
    );

    let (one, _) = delete_slide_and_reserialize_recording(&two, 0).expect("the first is deleted");
    assert!(open(&one).part("/ppt/slides/slide1.xml").is_none());
    assert!(open(&one)
        .part("/ppt/slides/_rels/slide1.xml.rels")
        .is_none());

    let (edited, new_part) =
        add_slide_and_reserialize(&one).expect("a deck with no slide1.xml takes a slide");
    assert_eq!(
        new_part, "/ppt/slides/slide3.xml",
        "the next number after the highest in use, never a reused one"
    );
    assert_eq!(
        layout_of(&edited, "/ppt/slides/_rels/slide3.xml.rels"),
        second_layout,
        "the layout of the slide that is first now"
    );
    assert_eq!(
        part_text(&edited, "/ppt/presentation.xml")
            .matches("<p:sldId ")
            .count(),
        2
    );
}

/// The "everything else byte-identical" half of the mission, generalized
/// to THREE legitimately-changed parts at once (unlike every single-part
/// primitive's own `assert_only_named_part_changed`, which is scoped to
/// exactly one -- see `xenon_model::edit::add_slide_and_reserialize`'s own
/// module doc comment for why this primitive touches three existing parts
/// rather than one).
#[test]
fn every_part_other_than_the_three_rewritten_ones_is_byte_identical() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let before = open(&original);
    let after = open(&edited);

    let rewritten = [
        "/ppt/presentation.xml",
        "/ppt/_rels/presentation.xml.rels",
        "/[Content_Types].xml",
    ];

    let mut checked = 0usize;
    for part in before.parts() {
        if rewritten.contains(&part.name()) {
            continue;
        }
        let after_part = after
            .part(part.name())
            .unwrap_or_else(|| panic!("{}: must still be present after the edit", part.name()));
        assert_eq!(
            after_part.bytes(),
            part.bytes(),
            "{}: must be byte-identical after add_slide_and_reserialize",
            part.name()
        );
        checked += 1;
    }
    // Sanity: the fixture has 15 parts total, 3 rewritten -> 12 checked.
    assert_eq!(
        checked, 12,
        "sanity: expected exactly 12 untouched parts checked"
    );
}

/// Proves the write actually reaches the ZIP-member level correctly too,
/// not just the OPC part-name lookup: an untouched part's raw (still
/// compressed) member bytes, method, and CRC32 are literally unchanged --
/// the same IO-REQ-6/7 clean-part guarantee `reassemble_with_edited_part`'s
/// own doc comment already states for the single-part primitives, checked
/// here for the multi-part path.
#[test]
fn an_untouched_parts_raw_zip_member_is_unchanged_down_to_the_crc32() {
    use xenon_opc::container::read_inventory;

    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let opc_limits = OpcLimits::default();
    let before_inv = read_inventory(&original, &opc_limits).expect("read original inventory");
    let after_inv = read_inventory(&edited, &opc_limits).expect("read edited inventory");

    let before_entry = before_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/theme/theme1.xml"))
        .expect("theme1.xml present before");
    let after_entry = after_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/theme/theme1.xml"))
        .expect("theme1.xml present after");

    assert_eq!(before_entry.crc32, after_entry.crc32);
    assert_eq!(before_entry.method, after_entry.method);
    assert_eq!(before_entry.compressed_size, after_entry.compressed_size);
}

// ---------------------------------------------------------- re-parse proof

/// Re-parses `[Content_Types].xml`/`presentation.xml.rels` fresh (a NEW
/// `ContentTypeMap`/`RelGraph`, via a completely independent `Package::open`
/// call that has no idea this file was ever edited) and confirms both the
/// new slide resolves correctly AND every original slide still does --
/// the "round-trips through a fresh parse without errors" proof.
#[test]
fn edited_package_reopens_with_zero_diagnostics_and_all_four_slides_resolve_via_rel_graph() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, new_part_name) =
        add_slide_and_reserialize(&original).expect("add_slide must succeed");

    let after = open(&edited);
    assert!(
        after.diagnostics().is_empty(),
        "a correctly-written package must reopen with zero diagnostics, got: {:?}",
        after.diagnostics()
    );

    let pres_name = after
        .rel_graph()
        .office_document()
        .expect("officeDocument rel present")
        .navigable_target()
        .expect("officeDocument navigable")
        .to_string();
    let slide_targets: Vec<&str> = after
        .rel_graph()
        .edges_from(&pres_name)
        .into_iter()
        .filter(|e| e.type_uri.ends_with("/slide"))
        .filter_map(|e| e.navigable_target())
        .collect();

    for expected in [
        "/ppt/slides/slide1.xml",
        "/ppt/slides/slide2.xml",
        "/ppt/slides/slide3.xml",
        new_part_name.as_str(),
    ] {
        assert!(
            slide_targets.contains(&expected),
            "{expected} must resolve navigably from presentation.xml's own rel graph, got: \
             {slide_targets:?}"
        );
    }
    assert_eq!(
        slide_targets.len(),
        4,
        "must resolve exactly 4 slide relationships"
    );
}

// ---------------------------------------------------------- idempotent-ish

/// Applying the primitive to its OWN output must mint slide 5 next (not
/// collide with slide 4) -- proves [`mint_next_slide_number`]'s own "scan
/// the CURRENT inventory every call" contract, not a value cached/assumed
/// from the original file.
#[test]
fn applying_add_slide_twice_in_a_row_mints_slide_5_the_second_time() {
    let original = corpus_pptx("three-slides.pptx");
    let (once, name1) = add_slide_and_reserialize(&original).expect("first add_slide");
    assert_eq!(name1, "/ppt/slides/slide4.xml");

    let (twice, name2) = add_slide_and_reserialize(&once).expect("second add_slide");
    assert_eq!(name2, "/ppt/slides/slide5.xml");

    let after = open(&twice);
    for n in 1..=5 {
        assert!(
            after.part(&format!("/ppt/slides/slide{n}.xml")).is_some(),
            "slide{n}.xml must be present after two applications"
        );
    }
}

/// `minimal.pptx` (a genuinely different, one-slide fixture, `sldId`
/// starting at exactly 256 -- ground truth, read directly): mints
/// slide2.xml and sldId 257, proving this isn't hardcoded to
/// `three-slides.pptx`'s own specific starting numbers.
#[test]
fn works_on_minimal_pptx_too_and_mints_slide_2_and_sldid_257() {
    let original = corpus_pptx("minimal.pptx");
    let (edited, new_part_name) =
        add_slide_and_reserialize(&original).expect("add_slide must succeed on minimal.pptx");
    assert_eq!(new_part_name, "/ppt/slides/slide2.xml");

    let after = open(&edited);
    let pres_text = String::from_utf8(
        after
            .part("/ppt/presentation.xml")
            .unwrap()
            .bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(pres_text.contains(r#"<p:sldId id="257""#));

    // minimal.pptx's own presentation.xml.rels has rId1 (slideMaster) and
    // rId2 (slide1) already -- the new one must be rId3, not colliding.
    let rels_text = String::from_utf8(
        after
            .part("/ppt/_rels/presentation.xml.rels")
            .unwrap()
            .bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(rels_text.contains(r#"Id="rId3""#));
}

// -------------------------------------------------------------- error paths

/// Hand-built minimal package: valid ZIP/OPC/content-types/rels shape, but
/// `presentation.xml` has NO `p:sldIdLst` at all (ECMA's own
/// `minOccurs="0")` -- proves [`EditError::PresentationHasNoSldIdLst`]'s
/// own stated v1 boundary actually fires rather than panicking or
/// silently synthesizing one.
mod synthetic {
    use super::*;

    /// The smallest-package-that-opens hand-built ZIP pattern
    /// `crates/xenon-model/tests/edit.rs`'s own `build_zip` already
    /// establishes -- Stored, method 0 (compression method is irrelevant
    /// to what is under test here).
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in members {
            let lho = u32::try_from(out.len()).expect("small archive");
            let size = u32::try_from(data.len()).expect("small member");
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x0021u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0x0021u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&lho.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_offset = u32::try_from(out.len()).expect("small archive");
        let cd_size = u32::try_from(cd.len()).expect("small archive");
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRES_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

    const SLIDE1_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;

    const SLIDE1_RELS_NO_LAYOUT: &[u8] =
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
</Relationships>"#;

    /// `p:sldIdLst` is entirely ABSENT (ECMA `minOccurs="0"`, this
    /// primitive's own stated v1 boundary).
    #[test]
    fn errors_cleanly_when_presentation_xml_has_no_sldidlst_at_all() {
        const PRES_NO_SLDIDLST: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

        let pkg = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRES_NO_SLDIDLST),
            ("ppt/_rels/presentation.xml.rels", PRES_RELS),
            ("ppt/slides/slide1.xml", SLIDE1_XML),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#,
            ),
        ]);

        let err = add_slide_and_reserialize(&pkg).expect_err("must fail: no p:sldIdLst");
        assert_eq!(
            err,
            EditError::PresentationHasNoSldIdLst {
                part_name: "/ppt/presentation.xml".to_string()
            }
        );
    }

    /// `slide1.xml.rels` parses but has no `slideLayout` relationship at
    /// all -- this primitive always reuses slide 1's own layout
    /// (`add_slide_and_reserialize`'s own stated v1 boundary), so it has
    /// nothing to copy.
    #[test]
    fn errors_cleanly_when_slide_1_has_no_layout_relationship() {
        const PRES_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
  </p:sldIdLst>
</p:presentation>"#;

        let pkg = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRES_XML),
            ("ppt/_rels/presentation.xml.rels", PRES_RELS),
            ("ppt/slides/slide1.xml", SLIDE1_XML),
            ("ppt/slides/_rels/slide1.xml.rels", SLIDE1_RELS_NO_LAYOUT),
        ]);

        let err = add_slide_and_reserialize(&pkg).expect_err("must fail: slide1 has no layout");
        assert_eq!(err, EditError::Slide1HasNoLayoutRelationship);
    }

    /// A completely missing `presentation.xml` reuses the same
    /// `EditError::PartNotFound` every other entry point in this module
    /// already reports for an absent target part.
    #[test]
    fn errors_cleanly_when_presentation_xml_is_entirely_missing() {
        let pkg = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/slides/slide1.xml", SLIDE1_XML),
        ]);

        let err = add_slide_and_reserialize(&pkg).expect_err("must fail: no presentation.xml");
        assert_eq!(
            err,
            EditError::PartNotFound {
                name: "/ppt/presentation.xml".to_string()
            }
        );
    }
}
