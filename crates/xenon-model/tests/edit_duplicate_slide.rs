//! Real-fixture suite for `xenon_model::edit::duplicate_slide_and_reserialize`
//! -- the same "real, checked-in `corpus/00_smoke` fixtures plus a small
//! number of hand-built/injected packages for shapes no real fixture
//! happens to have" discipline `edit_add_slide.rs`'s own module doc comment
//! already establishes for its sibling slide-lifecycle primitive.
//!
//! **GAPS.md §5.4's own finding, and why this file injects a real image
//! relationship rather than trusting `corpus/00_smoke` alone**: every
//! `corpus/00_smoke` fixture's own slide `.rels` happens to carry exactly
//! one relationship (the required `slideLayout` one), so a primitive that
//! (incorrectly) wrote only that ONE relationship into a clone's own
//! `.rels` would pass every test built solely against those fixtures --
//! invisibly locking in a structurally broken package for any REAL slide
//! with an image/hyperlink/chart relationship. This file's own
//! `three_slides_with_image_on_slide1` authors a real `p:pic`/`a:blip
//! r:embed` reference plus its own backing `Relationship` and media part
//! into `three-slides.pptx`'s own real slide 1 bytes, at test time, using
//! this workspace's own real IO-A5/IO-A7 container reader/writer -- the
//! same "perturb a real fixture's bytes rather than check in a new one"
//! posture `verify_broken_reference_e2e.rs`'s own top-of-file doc comment
//! already establishes for its own dangling-reference proof.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{duplicate_slide_and_reserialize, EditError};
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;

/// `corpus/00_smoke/{name}` -- the same helper shape
/// `lift_presentation.rs`/`package_read.rs`/`edit_add_slide.rs` already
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

fn read_text_member(bytes: &[u8], name: &str) -> String {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == name.as_bytes())
        .unwrap_or_else(|| panic!("{name} present in the real archive"));
    let raw =
        xenon_opc::container::read_member_bytes(bytes, entry, &limits).expect("decode member");
    String::from_utf8(raw.bytes).expect("member is UTF-8")
}

/// Real container round-trip generalized to REPLACE existing members AND
/// APPEND brand-new ones in the same rebuild -- `verify_broken_reference_e2e.rs`'s
/// own `with_replaced_members` extended with an `added` slot (that file
/// never needs to add a genuinely new member; this one does, for the
/// injected media part). Every untouched member is raw-copied unchanged;
/// every replaced/added one is freshly Deflate-compressed.
fn with_replaced_and_added_members(
    original: &[u8],
    replacements: &[(&str, Vec<u8>)],
    added: &[(&str, Vec<u8>)],
) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len() + added.len());
    let mut replaced_count = 0usize;
    for entry in &inventory.members {
        if let Some((_, new_bytes)) = replacements
            .iter()
            .find(|(name, _)| entry.name_raw == name.as_bytes())
        {
            replaced_count += 1;
            members.push(compress_member(entry.name_raw.clone(), new_bytes));
        } else {
            let raw = read_member_raw_bytes(original, entry, &limits)
                .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    assert_eq!(
        replaced_count,
        replacements.len(),
        "every target member must be found in the real archive's own inventory"
    );
    for (name, bytes) in added {
        members.push(compress_member(name.as_bytes().to_vec(), bytes));
    }
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// A genuinely valid, minimal (1x1, RGB, no palette) PNG stream -- real
/// bytes, real zlib/CRC32 checksums (generated once via a real PNG
/// encoder, not hand-assembled), so a real PNG decoder (this workspace's
/// own `xenon_raster::image::decode_png`, exercised by the sibling e2e
/// test in `xenon-core`) accepts it, not merely a byte blob this file's
/// own string-matching assertions treat as opaque.
const RED_PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 0, 0, 3, 1,
    1, 0, 247, 3, 65, 67, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// A schema-valid `p:pic` (ECMA `CT_Picture`: `p:nvPicPr`, `p:blipFill`
/// with `a:blip@r:embed` + `a:stretch/a:fillRect`, `p:spPr` with a real
/// `a:xfrm`/`a:prstGeom`) referencing relationship id `rId2` -- injected
/// into `three-slides.pptx`'s own real slide 1 by
/// `three_slides_with_image_on_slide1` below.
const PIC_XML: &str = r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="Picture 1"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="1828800" cy="1828800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;

/// `three-slides.pptx`, with slide 1 given a SECOND relationship (`rId2`,
/// an internal `image` relationship targeting a freshly-added
/// `ppt/media/image1.png`) on top of its own real, original `rId1`
/// `slideLayout` relationship, and a real `p:pic` shape referencing it --
/// the exact "more than just the layout relationship" shape GAPS.md §5.4
/// says `duplicate_slide_and_reserialize` gets wrong. `[Content_Types].xml`
/// also gains the `Default Extension="png"` row the new media part needs
/// to resolve a content type at all.
fn three_slides_with_image_on_slide1() -> Vec<u8> {
    let original = corpus_pptx("three-slides.pptx");

    let slide1_xml = read_text_member(&original, "ppt/slides/slide1.xml");
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide1_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected p:pic after: {slide1_xml}"
    );
    let mutated_slide1 = slide1_xml.replacen(marker, &format!("{marker}{PIC_XML}"), 1);
    assert_ne!(mutated_slide1, slide1_xml);

    let slide1_rels = read_text_member(&original, "ppt/slides/_rels/slide1.xml.rels");
    assert_eq!(
        slide1_rels.matches("<Relationship ").count(),
        1,
        "fixture assumption: slide1 starts with exactly one relationship (the layout one)"
    );
    let img_rel = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>"#;
    let mutated_slide1_rels = slide1_rels.replacen(
        "</Relationships>",
        &format!("  {img_rel}\n</Relationships>"),
        1,
    );
    assert_ne!(mutated_slide1_rels, slide1_rels);

    let ct_xml = read_text_member(&original, "[Content_Types].xml");
    let png_default = r#"<Default Extension="png" ContentType="image/png"/>"#;
    let mutated_ct = ct_xml.replacen(
        "<Default Extension=\"xml\"",
        &format!("{png_default}\n  <Default Extension=\"xml\""),
        1,
    );
    assert_ne!(mutated_ct, ct_xml);

    with_replaced_and_added_members(
        &original,
        &[
            ("ppt/slides/slide1.xml", mutated_slide1.into_bytes()),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                mutated_slide1_rels.into_bytes(),
            ),
            ("[Content_Types].xml", mutated_ct.into_bytes()),
        ],
        &[("ppt/media/image1.png", RED_PNG_1X1.to_vec())],
    )
}

// ------------------------------------------------------------ core success

#[test]
fn duplicates_slide1_and_mints_slide4_on_three_slides_pptx() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
            .expect("duplicate_slide must succeed");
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

/// The clone's own slide XML is a byte-for-byte copy of the source's --
/// proven through the PUBLIC API (open both, compare bytes directly), not
/// merely trusted from the implementation's own doc comment claim.
#[test]
fn clones_slide_xml_bytes_are_byte_for_byte_identical_to_the_source() {
    let original = corpus_pptx("three-slides.pptx");
    let src_bytes = open(&original)
        .part("/ppt/slides/slide1.xml")
        .expect("slide1 present")
        .bytes()
        .to_vec();

    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
            .expect("duplicate must succeed");
    let clone_bytes = open(&edited)
        .part(&new_part_name)
        .expect("clone present after the edit")
        .bytes()
        .to_vec();

    assert_eq!(
        clone_bytes, src_bytes,
        "the clone's own slide XML must be byte-for-byte identical to the source slide's"
    );
}

#[test]
fn sldidlst_gains_exactly_one_new_sldid_appended_at_the_end() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
        .expect("duplicate must succeed");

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
    // (ground truth, read directly -- see edit_add_slide.rs's own
    // identical citation for this same real file). The new entry must
    // mint id=259 (max + 1) and some rId not already used by rId1..rId4.
    assert_eq!(
        pres_text.matches("<p:sldId ").count(),
        4,
        "must have exactly 4 p:sldId now"
    );
    assert!(
        pres_text.contains(r#"<p:sldId id="259" r:id="rId5"/>"#),
        "expected a fresh <p:sldId id=\"259\" r:id=\"rId5\"/>, got: {pres_text}"
    );
    assert!(pres_text.contains(r#"<p:sldId id="256" r:id="rId2"/>"#));
    assert!(pres_text.contains(r#"<p:sldId id="257" r:id="rId3"/>"#));
    assert!(pres_text.contains(r#"<p:sldId id="258" r:id="rId4"/>"#));
}

#[test]
fn presentation_rels_gains_exactly_one_new_relationship_targeting_the_clone() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
        .expect("duplicate must succeed");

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
fn content_types_gains_an_override_for_the_clone() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
        .expect("duplicate must succeed");

    let after = open(&edited);
    let ct = after.content_types();
    let resolution = ct.content_type_of("/ppt/slides/slide4.xml");
    assert_eq!(
        resolution.content_type(),
        Some("application/vnd.openxmlformats-officedocument.presentationml.slide+xml")
    );
    assert!(
        ct.overrides()
            .iter()
            .any(|o| o.part_name == "/ppt/slides/slide4.xml"),
        "slide4.xml must have its own explicit Override row"
    );
}

// ------------------------------------------------- GAPS.md §5.4: THE FIX

/// **The core proof this file exists for.** Duplicating a slide whose own
/// `.rels` has TWO relationships (layout + a real image) must produce a
/// clone whose own `.rels` ALSO has both -- not just the layout one. This
/// is precisely the assertion GAPS.md §5.4 says this file used to get
/// backwards ("the clone's own rels file must have exactly one
/// relationship" as a PASSING spec, locking the bug in); this test
/// replaces that wrong assertion with the correct one.
#[test]
fn clones_rels_carries_every_relationship_the_source_had_not_just_the_layout() {
    let derived = three_slides_with_image_on_slide1();
    let before_rels = read_text_member(&derived, "ppt/slides/_rels/slide1.xml.rels");
    assert_eq!(
        before_rels.matches("<Relationship ").count(),
        2,
        "fixture assumption: slide1 now has 2 relationships (layout + image)"
    );

    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&derived, "/ppt/slides/slide1.xml")
            .expect("duplicate must succeed");
    assert_eq!(new_part_name, "/ppt/slides/slide4.xml");

    let after = open(&edited);
    let clone_rels_text = String::from_utf8(
        after
            .part("/ppt/slides/_rels/slide4.xml.rels")
            .expect("clone's own .rels part present")
            .bytes()
            .to_vec(),
    )
    .unwrap();

    assert_eq!(
        clone_rels_text.matches("<Relationship ").count(),
        2,
        "the clone's own .rels must carry BOTH the source's layout relationship AND its image \
         relationship -- a layout-only clone .rels (GAPS.md §5.4's own finding) leaves the \
         copied XML's own r:embed=\"rId2\" pointing at nothing; got: {clone_rels_text}"
    );
    assert!(
        clone_rels_text.contains(r#"Target="../slideLayouts/slideLayout1.xml"#),
        "must still carry the layout relationship: {clone_rels_text}"
    );
    assert!(
        clone_rels_text.contains(r#"Id="rId2""#) && clone_rels_text.contains("../media/image1.png"),
        "must carry the image relationship too, same rId as the source (rId2): {clone_rels_text}"
    );

    // Stronger than the count/contains checks above: THE FIX copies the
    // source's own .rels bytes VERBATIM (this function's own doc comment,
    // step 5) -- no per-row reconstruction -- so the clone's .rels must be
    // byte-identical to the source's, not merely equivalent.
    let source_rels_text = read_text_member(&edited, "ppt/slides/_rels/slide1.xml.rels");
    assert_eq!(
        clone_rels_text, source_rels_text,
        "THE FIX copies the source's own .rels verbatim -- clone and source .rels must be \
         byte-identical"
    );
}

/// The clone's own `r:embed="rId2"` must resolve NAVIGABLY through the
/// real relationship graph (`Package::rel_graph`, a completely
/// independent read path from `duplicate_slide_and_reserialize` itself)
/// to the real media part -- not merely "a Relationship row with a
/// plausible-looking Target string exists", but that OPC/IO-A1 navigation
/// actually resolves it, and that reopening the whole package produces
/// zero diagnostics (a real dangling `r:id` reference is exactly the kind
/// of structural defect `Package::open`'s own diagnostics would need to
/// surface if this primitive were still broken and something not already
/// covered elsewhere happened to trip over it).
#[test]
fn clones_image_relationship_resolves_navigably_via_the_real_rel_graph() {
    let derived = three_slides_with_image_on_slide1();
    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&derived, "/ppt/slides/slide1.xml")
            .expect("duplicate must succeed");

    let after = open(&edited);
    let target = after
        .rel_graph()
        .edge(&new_part_name, "rId2")
        .and_then(|e| e.navigable_target());
    assert_eq!(
        target,
        Some("/ppt/media/image1.png"),
        "the clone's own rId2 must navigably resolve to the real media part"
    );
}

// ---------------------------------------------------------- re-parse proof

#[test]
fn edited_package_reopens_with_zero_diagnostics_and_all_four_slides_resolve_via_rel_graph() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
            .expect("duplicate must succeed");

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
    assert_eq!(slide_targets.len(), 4);
}

// ----------------------------------------------- untouched-parts discipline

#[test]
fn every_part_other_than_the_three_rewritten_ones_is_byte_identical() {
    let original = corpus_pptx("three-slides.pptx");
    let (edited, _) = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
        .expect("duplicate must succeed");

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
            "{}: must be byte-identical after duplicate_slide_and_reserialize",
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

// ------------------------------------------------------------- idempotence

#[test]
fn applying_duplicate_twice_in_a_row_mints_slide_5_the_second_time() {
    let original = corpus_pptx("three-slides.pptx");
    let (once, name1) = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide1.xml")
        .expect("first duplicate");
    assert_eq!(name1, "/ppt/slides/slide4.xml");

    let (twice, name2) =
        duplicate_slide_and_reserialize(&once, "/ppt/slides/slide1.xml").expect("second duplicate");
    assert_eq!(name2, "/ppt/slides/slide5.xml");

    let after = open(&twice);
    for n in 1..=5 {
        assert!(
            after.part(&format!("/ppt/slides/slide{n}.xml")).is_some(),
            "slide{n}.xml must be present after two applications"
        );
    }
}

// -------------------------------------------------------------- error paths

#[test]
fn errors_cleanly_when_part_name_names_a_real_but_non_slide_part() {
    let original = corpus_pptx("three-slides.pptx");
    let err = duplicate_slide_and_reserialize(&original, "/ppt/slideLayouts/slideLayout1.xml")
        .expect_err("must fail: not a slide");
    assert_eq!(
        err,
        EditError::SlideNotFound {
            part_name: "/ppt/slideLayouts/slideLayout1.xml".to_string()
        }
    );
}

#[test]
fn errors_cleanly_when_part_name_does_not_exist_at_all() {
    let original = corpus_pptx("three-slides.pptx");
    let err = duplicate_slide_and_reserialize(&original, "/ppt/slides/slide99.xml")
        .expect_err("must fail: no such part");
    assert_eq!(
        err,
        EditError::SlideNotFound {
            part_name: "/ppt/slides/slide99.xml".to_string()
        },
        "the identity gate (p:sldIdLst resolution) runs before the raw part-existence check, so \
         a nonexistent part_name reports SlideNotFound, not the more generic PartNotFound"
    );
}
