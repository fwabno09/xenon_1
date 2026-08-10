//! Real-fixture suite for `xenon_model::edit::set_document_author_and_reserialize`
//! -- this crate's first WRITE primitive that touches a genuinely
//! PACKAGE-level property (`docProps/core.xml`'s own `dc:creator`) rather
//! than a part- or shape-level one, and the first that may need to create
//! a brand-new part, a new `[Content_Types].xml` `Override`, AND a new
//! PACKAGE-ROOT relationship (`/_rels/.rels`, not a part-scoped `.rels`)
//! all in one call. Real, checked-in `corpus/00_smoke` fixtures for the
//! "part absent" path (neither fixture this crate's own corpus carries
//! has a `docProps/core.xml` at all, confirmed directly), plus one
//! locally-built fixture (real corpus bytes with a hand-authored
//! `docProps/core.xml` spliced in) for the "part already exists" paths no
//! real corpus fixture happens to cover.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{set_document_author_and_reserialize, EditError};
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip};
use xenon_xml::guard::XmlLimits;

/// `corpus/00_smoke/{name}` -- the same helper shape
/// `edit_add_slide.rs`/`lift_presentation.rs`/`package_read.rs` already
/// establish.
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

/// Every member of `base`, decompressed and freshly Deflate-recompressed,
/// plus one new/replaced member (`extra_name`/`extra_bytes`) -- a small,
/// self-contained ZIP-splice test helper (not a reimplementation of any
/// production reassembly logic under test elsewhere in this suite) used
/// here purely to build a "package that already has a docProps/core.xml"
/// fixture, which no real `corpus/00_smoke` file happens to be.
fn splice_member(base: &[u8], extra_name: &str, extra_bytes: &[u8]) -> Vec<u8> {
    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(base, &opc_limits).expect("base inventory reads");
    let mut members = Vec::with_capacity(inventory.members.len() + 1);
    let mut replaced = false;
    for entry in &inventory.members {
        let member = read_member_bytes(base, entry, &opc_limits).expect("base member reads");
        if entry.name_raw == extra_name.trim_start_matches('/').as_bytes() {
            members.push(compress_member(entry.name_raw.clone(), extra_bytes));
            replaced = true;
        } else {
            members.push(compress_member(entry.name_raw.clone(), &member.bytes));
        }
    }
    if !replaced {
        members.push(compress_member(
            extra_name.trim_start_matches('/').as_bytes().to_vec(),
            extra_bytes,
        ));
    }
    write_zip(&members).expect("re-zip ok")
}

const CORE_XML_WITH_CREATOR: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Existing Title</dc:title><dc:creator>Original Author</dc:creator><cp:lastModifiedBy>Original Author</cp:lastModifiedBy></cp:coreProperties>"#;

const CORE_XML_WITH_SELF_CLOSING_CREATOR: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Existing Title</dc:title><dc:creator/></cp:coreProperties>"#;

const CORE_XML_NO_CREATOR: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Existing Title</dc:title></cp:coreProperties>"#;

// -------------------------------------------------------- part-absent path

/// The COMMON case (this crate's own corpus confirms it directly): neither
/// real fixture has a `docProps/core.xml` at all. This test proves the
/// full create path -- the new part exists with the right text, AND the
/// package is still openable end-to-end through the real, public
/// [`Package::open`] read path afterward (not just "the bytes we wrote
/// happen to contain the right substring").
#[test]
fn creates_the_core_properties_part_when_the_package_has_none() {
    let base = corpus_pptx("one-title.pptx");
    let edited = set_document_author_and_reserialize(&base, "Filip Wabno").expect("author set ok");

    // Package must still open cleanly end to end.
    let _pkg = open(&edited);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("docProps/core.xml now exists");
    let core_bytes = read_member_bytes(&edited, core_entry, &opc_limits)
        .expect("core.xml reads")
        .bytes;
    let core_text = String::from_utf8(core_bytes).expect("utf8");
    assert!(
        core_text.contains("<dc:creator>Filip Wabno</dc:creator>"),
        "core.xml must contain the new dc:creator element with the exact author text: {core_text}"
    );

    let ct_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/[Content_Types].xml"))
        .expect("content types part exists");
    let ct_bytes = read_member_bytes(&edited, ct_entry, &opc_limits)
        .expect("ct reads")
        .bytes;
    let ct_text = String::from_utf8(ct_bytes).expect("utf8");
    assert!(
        ct_text.contains(r#"PartName="/docProps/core.xml""#)
            && ct_text.contains("core-properties+xml"),
        "[Content_Types].xml must gain an Override row for the new part: {ct_text}"
    );

    let rels_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/_rels/.rels"))
        .expect("root rels part exists");
    let rels_bytes = read_member_bytes(&edited, rels_entry, &opc_limits)
        .expect("rels reads")
        .bytes;
    let rels_text = String::from_utf8(rels_bytes).expect("utf8");
    assert!(
        rels_text.contains("metadata/core-properties") && rels_text.contains("docProps/core.xml"),
        "root /_rels/.rels must gain a relationship to the new part: {rels_text}"
    );
    // The pre-existing officeDocument relationship must survive untouched
    // alongside the new one -- this is an APPEND, not a replace.
    assert!(
        rels_text.contains("officeDocument"),
        "the package's own pre-existing officeDocument relationship must survive: {rels_text}"
    );
}

/// STRUCTURE, not just presence: every OTHER real part (the slide itself,
/// carrying its own real "Hello Xenon" title text) must survive completely
/// untouched -- this primitive's own edit is confined to exactly the three
/// parts its own doc comment names, nothing else.
#[test]
fn leaves_every_other_real_part_untouched() {
    let base = corpus_pptx("one-title.pptx");
    let edited = set_document_author_and_reserialize(&base, "Filip Wabno").expect("author set ok");

    let opc_limits = OpcLimits::default();
    let base_inventory = read_inventory(&base, &opc_limits).expect("base inventory reads");
    let edited_inventory = read_inventory(&edited, &opc_limits).expect("edited inventory reads");

    let slide_entry = base_inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
        .expect("slide exists in base");
    let slide_before = read_member_bytes(&base, slide_entry, &opc_limits)
        .expect("reads")
        .bytes;

    let edited_slide_entry = edited_inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
        .expect("slide exists in edited");
    let slide_after = read_member_bytes(&edited, edited_slide_entry, &opc_limits)
        .expect("reads")
        .bytes;

    assert_eq!(
        slide_before, slide_after,
        "the slide part itself must be byte-identical -- this edit never touches slide content"
    );
}

// ---------------------------------------------------- part-present, no dc:creator

#[test]
fn appends_dc_creator_when_the_part_exists_but_has_no_creator_element_yet() {
    let base = splice_member(
        &corpus_pptx("one-title.pptx"),
        "/docProps/core.xml",
        CORE_XML_NO_CREATOR,
    );
    let edited = set_document_author_and_reserialize(&base, "Filip Wabno").expect("author set ok");
    let _pkg = open(&edited);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("core.xml exists");
    let core_text = String::from_utf8(
        read_member_bytes(&edited, core_entry, &opc_limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf8");

    assert!(
        core_text.contains("<dc:creator>Filip Wabno</dc:creator>"),
        "must append a real dc:creator element: {core_text}"
    );
    assert!(
        core_text.contains("<dc:title>Existing Title</dc:title>"),
        "the pre-existing dc:title sibling must survive untouched: {core_text}"
    );
}

// -------------------------------------------- part-present, overwrite path

/// The REAL "overwrite an already-populated value" proof this project's
/// own standing test-coverage discipline requires: the fixture's
/// `dc:creator` already carries a real, non-empty value ("Original
/// Author") before this edit -- the result must show ONLY the new value,
/// with the old one genuinely gone, not merely "some value is present."
#[test]
fn overwrites_an_already_populated_dc_creator_not_merely_fills_an_absent_one() {
    let base = splice_member(
        &corpus_pptx("one-title.pptx"),
        "/docProps/core.xml",
        CORE_XML_WITH_CREATOR,
    );
    let edited = set_document_author_and_reserialize(&base, "Filip Wabno").expect("author set ok");
    let _pkg = open(&edited);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("core.xml exists");
    let core_text = String::from_utf8(
        read_member_bytes(&edited, core_entry, &opc_limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf8");

    assert!(
        core_text.contains("<dc:creator>Filip Wabno</dc:creator>"),
        "must show the new author: {core_text}"
    );
    assert!(
        !core_text.contains("<dc:creator>Original Author</dc:creator>"),
        "the OLD dc:creator element must be genuinely replaced, not left alongside the new \
         one (cp:lastModifiedBy legitimately keeps its own separate, untouched \"Original \
         Author\" text below, so this checks the specific old ELEMENT, not a blanket \
         substring): {core_text}"
    );
    assert!(
        core_text.contains("<dc:title>Existing Title</dc:title>"),
        "an unrelated sibling property (dc:title) must survive untouched: {core_text}"
    );
    // cp:lastModifiedBy also happens to carry the string "Original Author"
    // in this fixture -- confirm this edit touches ONLY dc:creator, not
    // every element that happens to contain that text.
    assert!(
        core_text.contains("<cp:lastModifiedBy>Original Author</cp:lastModifiedBy>"),
        "an unrelated sibling property (cp:lastModifiedBy) sharing the same OLD text must \
         survive completely untouched -- this edit must target dc:creator specifically, not \
         every element containing the old author string: {core_text}"
    );
}

/// The self-closing-element authoring state (`<dc:creator/>`, a real,
/// legal "present but empty" form some real tools write) must be rewritten
/// to hold real text, not left self-closing or double-inserted alongside
/// it.
#[test]
fn rewrites_a_self_closing_dc_creator_element_to_hold_real_text() {
    let base = splice_member(
        &corpus_pptx("one-title.pptx"),
        "/docProps/core.xml",
        CORE_XML_WITH_SELF_CLOSING_CREATOR,
    );
    let edited = set_document_author_and_reserialize(&base, "Filip Wabno").expect("author set ok");
    let _pkg = open(&edited);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("core.xml exists");
    let core_text = String::from_utf8(
        read_member_bytes(&edited, core_entry, &opc_limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf8");

    assert!(
        core_text.contains("<dc:creator>Filip Wabno</dc:creator>"),
        "must rewrite the self-closing element to hold real text: {core_text}"
    );
    assert!(
        !core_text.contains("<dc:creator/>"),
        "the old self-closing form must be gone: {core_text}"
    );
    assert_eq!(
        core_text.matches("dc:creator").count(),
        2,
        "exactly one dc:creator element (open+close tag = 2 substring hits), not a duplicate: \
         {core_text}"
    );
}

/// Calling this primitive TWICE in a row (a realistic caller pattern --
/// e.g. a user changing their mind about the author before saving) must
/// converge on the SECOND value, proving the overwrite path works through
/// the primitive's own full public entry point end to end, not just
/// against a hand-spliced fixture.
#[test]
fn calling_twice_in_a_row_converges_on_the_second_authors_name() {
    let base = corpus_pptx("minimal.pptx");
    let first = set_document_author_and_reserialize(&base, "Alice Author").expect("first ok");
    let second = set_document_author_and_reserialize(&first, "Filip Wabno").expect("second ok");
    let _pkg = open(&second);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&second, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("core.xml exists");
    let core_text = String::from_utf8(
        read_member_bytes(&second, core_entry, &opc_limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf8");

    assert!(core_text.contains("<dc:creator>Filip Wabno</dc:creator>"));
    assert!(!core_text.contains("Alice Author"));

    // Exactly one docProps/core.xml member in the final package -- the
    // second call's "is_new_part" check must have correctly found the
    // part the first call created, not blindly appended a duplicate.
    let core_count = inventory
        .members
        .iter()
        .filter(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .count();
    assert_eq!(core_count, 1, "exactly one core.xml part, not a duplicate");
}

// --------------------------------------------------------------- error path

#[test]
fn rejects_illegal_xml_control_characters_before_touching_pptx_bytes() {
    let base = corpus_pptx("one-title.pptx");
    let result = set_document_author_and_reserialize(&base, "bad\u{0}author");
    assert!(matches!(result, Err(EditError::InvalidAuthorText)));
}

/// The author text must be XML-escaped, not written raw -- an author
/// containing `&`/`<` must not corrupt the surrounding XML structure.
#[test]
fn escapes_xml_special_characters_in_the_author_text() {
    let base = corpus_pptx("one-title.pptx");
    let edited =
        set_document_author_and_reserialize(&base, "Filip <Wabno> & Co").expect("author set ok");
    // Must still be well-formed XML the real reader can open.
    let _pkg = open(&edited);

    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &opc_limits).expect("inventory reads");
    let core_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/docProps/core.xml"))
        .expect("core.xml exists");
    let core_text = String::from_utf8(
        read_member_bytes(&edited, core_entry, &opc_limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf8");
    assert!(
        core_text.contains("Filip &lt;Wabno&gt; &amp; Co"),
        "special characters must be escaped: {core_text}"
    );
}
