//! Real end-to-end proof for [`xenon_core::engine::Engine::verify`] --
//! App. L C.2's frozen `verify(opts_json) -> report_json`, reached through
//! the public `Engine` facade exactly as an FFI/WASM/CLI binding would
//! reach it (`Engine::open` on real `.pptx` bytes, then `verify` on the
//! resulting handle), not through the free function
//! `xenon_core::verify::verify_document` that its own
//! `verify_document_e2e.rs` already covers.
//!
//! **What this file is actually for.** Before this run, `verify_document`
//! existed, produced real diagnostics, and was well tested -- but nothing
//! outside its own tests ever called it: no `Engine` method, no CLI
//! command. A report a caller cannot obtain is not a feature. So the
//! assertion that matters here is not "the off-slide detector works"
//! (`verify_document_e2e.rs` proves that against the same derived deck);
//! it is "a real defect in a real deck comes back **out of
//! `Engine::verify`**, in the report JSON, attributed to the right
//! slide".
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: the same reason `verify_document_e2e.rs`
//! gives, and by the same real machinery. `corpus/00_smoke/*.pptx` is a
//! governed corpus (SPEC-20 territory, per-fixture manifest + intake
//! sign-off, `tools/build_smoke_fixtures.ps1`) that this spec "must not
//! own", and none of its fixtures happens to contain an off-slide shape.
//! One is built at test time from `three-slides.pptx`'s own real bytes
//! through this workspace's real IO-A5/IO-A7 container reader and writer,
//! every untouched member carried through as a raw byte-for-byte copy.
//!
//! **Scope honesty.** `Engine::verify` exposes exactly what
//! `xenon_core::verify` implements: one (`off-slide`) of SPEC-06's nine
//! diagnostic classes, with all three oracle sections `not_run`. Nothing
//! in this file asserts otherwise -- the "clean deck" case below asserts
//! an *empty* diagnostics array, which is a statement about the one
//! detector that ran, not a clean bill of health for the eight that do
//! not exist.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real, valid deck through the Engine facade")
}

/// Real container round-trip: every member of `original` is carried
/// through unchanged (raw compressed bytes, untouched method/CRC) except
/// `target_name`, whose content is replaced by `new_bytes` and freshly
/// Deflate-compressed. Real `xenon-opc` reader + writer end to end
/// (IO-REQ-6/7) -- the identical helper `verify_document_e2e.rs` uses,
/// duplicated rather than shared because Rust integration tests are
/// separate crates and this workspace has no test-support crate (adding
/// one to share thirty lines would be a bigger change than the wiring
/// this file exists to prove).
fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
    let mut replaced = false;
    for entry in &inventory.members {
        if entry.name_raw == target_name.as_bytes() {
            replaced = true;
            members.push(compress_member(entry.name_raw.clone(), &new_bytes));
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
    assert!(
        replaced,
        "target member {target_name:?} was not found in the real archive's own inventory"
    );
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// One real, on-slide shape (the same block `ascii-text.pptx`'s own
/// slide1.xml already authors and this workspace's lift already proves
/// lifts correctly) at a deliberately off-slide offset.
const OFF_SLIDE_SHAPE_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="-2000000" y="914400"/><a:ext cx="6096000" cy="1143000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>pushed off slide</a:t></a:r></a:p></p:txBody></p:sp>"#;

/// Inject [`OFF_SLIDE_SHAPE_XML`] into `slide_xml` right after its
/// `<p:grpSpPr/>` (the exact position `ascii-text.pptx`'s own authored
/// slide1.xml already uses for its one real shape -- matching known-good
/// sibling order rather than guessing a schema-legal insertion point).
fn inject_off_slide_shape(slide_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shape after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{OFF_SLIDE_SHAPE_XML}"), 1)
}

/// A three-slide deck whose slide **2** (and only slide 2) carries one
/// real off-slide shape.
fn three_slide_deck_with_off_slide_shape_on_slide_two() -> Vec<u8> {
    let original = corpus_pptx("three-slides.pptx");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read inventory");
    let slide2_entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == b"ppt/slides/slide2.xml")
        .expect("three-slides.pptx has a ppt/slides/slide2.xml member");
    let slide2_xml_bytes = read_member_bytes(&original, slide2_entry, &limits)
        .expect("decode the real slide2.xml")
        .bytes;
    let slide2_xml = String::from_utf8(slide2_xml_bytes).expect("slide2.xml is UTF-8");
    let mutated_slide2 = inject_off_slide_shape(&slide2_xml);
    assert_ne!(
        mutated_slide2, slide2_xml,
        "the injection must actually change the bytes"
    );
    with_replaced_member(
        &original,
        "ppt/slides/slide2.xml",
        mutated_slide2.into_bytes(),
    )
}

/// The core proof: a real off-slide shape on the *second* of three real
/// slides comes back out of `Engine::verify` as a real `off-slide`
/// diagnostic attributed to slide **2**, with the report's own summary
/// counts agreeing.
///
/// Slide number is asserted through the report JSON's own `"slide":2`
/// field, and the two untouched siblings are asserted absent by the
/// diagnostics array having exactly one element -- the ORDER bug class
/// this project's standing rule requires a test for: an off-by-one in
/// the 1-based slide numbering, or an `Engine::verify` that quietly
/// verified only the first slide, would both survive a presence-only
/// `contains("off-slide")` check and both fail here.
#[test]
fn engine_verify_surfaces_a_real_off_slide_defect_on_the_correct_slide_of_a_real_deck() {
    let derived = three_slide_deck_with_off_slide_shape_on_slide_two();
    let mut engine = open_engine(&derived);
    // Sanity first: a broken round-trip would otherwise masquerade as a
    // detection failure for entirely the wrong reason.
    assert_eq!(engine.slide_count(), 3);

    let report = engine
        .verify("{}")
        .expect("verify a derived-but-valid deck through the Engine");

    assert!(
        report.contains(r#""document":{"slide_count":3,"#),
        "report must describe the whole 3-slide deck: {report}"
    );
    assert!(
        report.contains(
            r#""skipped_detectors":["overflow:not_implemented","autofit-mismatch:not_implemented"]"#
        ),
        "every part of the derived deck must still parse and lift, and no \
         `checks` filter was given so only the two always-unimplemented \
         classes are named: {report}"
    );
    assert_eq!(
        report.matches(r#""class":"off-slide""#).count(),
        1,
        "exactly one off-slide shape was injected, on exactly one slide: {report}"
    );
    assert!(
        report.contains(r#""class":"off-slide","severity":"error","slide":2,"#),
        "the shape was injected into slide2.xml, presentation-order index 2 \
         (p:sldIdLst: slide1.xml, slide2.xml, slide3.xml); an off-by-one in \
         verify_package's 1-based slide numbering would attribute it to \
         slide 1 or 3: {report}"
    );
    // The injected shape's own run authors no direct `a:latin`, so it
    // inherits `three-slides.pptx`'s own real theme minor-latin slot
    // (`Calibri`) and genuinely substitutes -- a second, real diagnostic
    // this same injection has always carried latent, now surfaced by
    // `detect_font_substitution`. `infos` therefore reads 1, not 0.
    assert_eq!(
        report.matches(r#""class":"font-substitution""#).count(),
        1,
        "the injected shape's inherited Calibri genuinely substitutes to Carlito: {report}"
    );
    assert!(
        report.contains(r#""summary":{"errors":1,"warnings":0,"infos":1,"abstentions":0,"#),
        "the report's own severity counts must agree with its diagnostics: {report}"
    );
    // DX-REQ-18: the diagnostic carries a real, mechanically-actionable
    // hint, not just a class/severity label.
    assert!(
        report.contains(r#""action":"move_shape""#),
        "off-slide diagnostics carry a move_shape hint: {report}"
    );
}

/// The negative control for the test above. Without it, that test would
/// also pass against an implementation that emits an off-slide diagnostic
/// for everything it is handed.
///
/// Two fixtures, because they control for different things.
/// `three-slides.pptx` is the *pristine* form of the derived deck above,
/// so a clean report from it proves the injected shape -- not the deck --
/// is what the detector reacted to; but every one of its slides has an
/// empty `spTree`, so it can never exercise "a real shape was examined and
/// correctly *not* flagged [off-slide]". `ascii-text.pptx` does exactly
/// that: one real, authored, entirely on-slide text box that a detector
/// with wrong slide bounds (or an inverted containment test) would flag.
///
/// **`ascii-text.pptx` is not diagnostic-free overall** (only
/// off-slide-free, this test's own actual scope): its one real run
/// inherits the fixture's own theme `Calibri` minor-latin slot and
/// genuinely substitutes to Carlito, so `detect_font_substitution`
/// correctly reports that real, separate finding -- asserted directly
/// below rather than papered over by a blanket empty-diagnostics check
/// that would silently start failing every time a new, correct detector
/// wires up against this same fixture.
#[test]
fn engine_verify_reports_no_diagnostics_for_unmodified_corpus_fixtures() {
    let mut shapeless = open_engine(&corpus_pptx("three-slides.pptx"));
    let report = shapeless.verify("{}").expect("verify the pristine fixture");
    assert!(
        report.contains(r#""document":{"slide_count":3,"#),
        "{report}"
    );
    assert!(report.contains(r#""diagnostics":[]"#), "{report}");
    assert!(
        report.contains(r#""summary":{"errors":0,"warnings":0,"infos":0,"abstentions":0,"#),
        "{report}"
    );

    let mut with_a_real_shape = open_engine(&corpus_pptx("ascii-text.pptx"));
    let report = with_a_real_shape
        .verify("{}")
        .expect("verify the pristine fixture");
    assert!(
        report.contains(r#""document":{"slide_count":1,"#),
        "{report}"
    );
    assert!(
        !report.contains(r#""class":"off-slide""#),
        "a real, correctly-placed shape must not be flagged as off-slide: {report}"
    );
    assert!(
        report.contains(r#""class":"font-substitution","severity":"info""#),
        "the fixture's own real Calibri->Carlito substitution must still be \
         reported (this is the one real, separate, non-off-slide finding \
         this exact fixture carries): {report}"
    );
    assert!(
        report.contains(r#""summary":{"errors":0,"warnings":0,"infos":1,"abstentions":0,"#),
        "{report}"
    );
}

/// Detection must not be positional luck: the same injected shape on
/// slide **1** is attributed to slide 1, on the same deck built the same
/// way. Together with the slide-2 case this pins the numbering at both
/// ends of the loop rather than at one arbitrary index (a
/// `slide_number = 2` constant, or a loop that only ever reports its
/// last/first iteration, passes exactly one of these two tests).
#[test]
fn engine_verify_attributes_the_same_defect_to_slide_one_when_it_is_authored_there() {
    let original = corpus_pptx("three-slides.pptx");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&original, &limits).expect("read inventory");
    let slide1_entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == b"ppt/slides/slide1.xml")
        .expect("three-slides.pptx has a ppt/slides/slide1.xml member");
    let slide1_xml = String::from_utf8(
        read_member_bytes(&original, slide1_entry, &limits)
            .expect("decode the real slide1.xml")
            .bytes,
    )
    .expect("slide1.xml is UTF-8");
    let derived = with_replaced_member(
        &original,
        "ppt/slides/slide1.xml",
        inject_off_slide_shape(&slide1_xml).into_bytes(),
    );

    let mut engine = open_engine(&derived);
    let report = engine.verify("{}").expect("verify the derived deck");
    assert_eq!(
        report.matches(r#""class":"off-slide""#).count(),
        1,
        "{report}"
    );
    assert!(
        report.contains(r#""class":"off-slide","severity":"error","slide":1,"#),
        "{report}"
    );
}
