//! Real end-to-end proof for [`xenon_core::verify::map_duplicate_id`]:
//! the widened `DiagnosticClass::DuplicateId` taxonomy record, sourced
//! from a real upstream `xenon_model::diag::Diagnostic::DuplicateId` the
//! per-slide lift pass already pushes (`xenon_model::lift::Ctx::
//! alloc_id`, real since DM-A1 was first implemented) but that, before
//! this round, was never read past lift time by any production
//! `xenon-core` entry point -- `map_duplicate_id`'s own doc comment names
//! the detection/reporting split; this file only exercises the public
//! `verify_document` entry point.
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: the same SPEC-20-governance reason
//! `verify_broken_reference_e2e.rs`'s own top-of-file doc comment already
//! gives for its own dangling-rel proof. `three-slides.pptx`'s own real
//! `ppt/slides/slide2.xml` (an otherwise-empty slide -- one root
//! `p:cNvPr id="1"` on the group shape and nothing else) is mutated **at
//! test time** to inject two real `p:sp` shapes that deliberately share
//! one authored `p:cNvPr@id`, using this workspace's own real IO-A5/IO-A7
//! container reader/writer -- every untouched member carried through as a
//! raw copy, only the one deliberately mutated slide part recompressed
//! (the identical `with_replaced_members` recipe
//! `verify_broken_reference_e2e.rs` already establishes, duplicated here
//! per this crate's own established "small, genuinely-shared-in-spirit-
//! only helper duplicated per call site" pattern -- see
//! `crate::presentation::SLIDE_LAYOUT_REL_SUFFIX`'s own doc comment for
//! the same precedent, since Rust test binaries don't share code across
//! separate `tests/*.rs` files without a `tests/common` module this crate
//! does not otherwise have).
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::render::slide_part_names;
use xenon_core::verify::verify_document;
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_verify::diagnostic::{DiagnosticClass, ObjectId, Severity};
use xenon_verify::json::JsonValue;
use xenon_xml::guard::XmlLimits;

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

/// Real container round-trip: every member of `original` is carried
/// through unchanged except each `(target_name, new_bytes)` pair, which is
/// replaced and freshly Deflate-compressed -- the identical
/// `xenon-opc` reader + writer recipe `verify_broken_reference_e2e.rs`'s
/// own `with_replaced_members` already establishes.
fn with_replaced_members(original: &[u8], replacements: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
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
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

fn read_text_member(bytes: &[u8], name: &str) -> String {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == name.as_bytes())
        .unwrap_or_else(|| panic!("{name} present in the real archive"));
    let raw = read_member_bytes(bytes, entry, &limits).expect("decode member");
    String::from_utf8(raw.bytes).expect("member is UTF-8")
}

/// Two real, on-slide `p:sp` shapes sharing one authored `p:cNvPr@id`
/// (`5`) -- everything else about them (geometry, text) distinct, so a
/// bug that collapsed the two into one shape, or that misattributed the
/// diagnostic's `object_id`, would be visible some other way too.
const DUP_ID_SHAPES_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="TextBox A"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="2000000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>first</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="TextBox B"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="2600000"/><a:ext cx="2000000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>second</a:t></a:r></a:p></p:txBody></p:sp>"#;

/// Three real `p:sp` shapes all sharing one authored `p:cNvPr@id` (`9`)
/// -- the multi-duplicate case: two `DuplicateId` records must come out,
/// with ordinals `1` and `2` respectively (not both `1`, which is the
/// bug a per-slide-instead-of-per-`cnvpr_id` counter would produce).
const TRIPLE_DUP_ID_SHAPES_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="TextBox A"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="1000000" cy="400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>one</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="TextBox B"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="1600000"/><a:ext cx="1000000" cy="400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>two</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="TextBox C"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="2300000"/><a:ext cx="1000000" cy="400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>three</a:t></a:r></a:p></p:txBody></p:sp>"#;

fn inject_shapes(slide_xml: &str, shapes_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shapes after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{shapes_xml}"), 1)
}

fn detail_int(pairs: &[(String, JsonValue)], key: &str) -> i64 {
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, JsonValue::Int(n))) => *n,
        other => panic!("expected int detail {key:?}, got {other:?}"),
    }
}

fn detail_str<'a>(pairs: &'a [(String, JsonValue)], key: &str) -> &'a str {
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, JsonValue::Str(s))) => s,
        other => panic!("expected string detail {key:?}, got {other:?}"),
    }
}

/// Real presentation-order part name for `three-slides.pptx`'s own slide
/// 2, independently resolved through the exact same production lookup
/// [`xenon_core::verify::verify_package_cancellable`] itself uses
/// (`slide_part_names`, since this basic fixture's own lexical part-name
/// order already agrees with its `p:sldIdLst` presentation order -- the
/// same assumption `verify_off_slide_e2e.rs`'s own single-slide test
/// already makes for slide 1) -- not a literal string guessed independent
/// of the real API, so a future change to the part-name lookup form
/// (leading slash, case, ...) cannot silently desync this test's expected
/// `ObjectId` from what the production code actually derives.
fn slide2_part_name(bytes: &[u8]) -> String {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(bytes, &opc_limits, &xml_limits).expect("open derived deck");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 3, "three-slides.pptx has three slide parts");
    names[1].clone()
}

/// The core proof: one real duplicated `cNvPr@id` on slide 2 produces
/// exactly one real `DiagnosticClass::DuplicateId` record, with the full
/// Appendix E detail dictionary (`cnvpr_id`/`ordinal`/`suffix`, all
/// required), the correct slide number, `warning` severity, no hint
/// (Appendix E's own quick-reference card: `duplicate-id`'s hint action
/// is `none`), and an `object_id` that is the exact
/// `ObjectId::derive_shape_dup` value the real lift pass itself already
/// assigned the second shape -- not just "some id", but the *same* id an
/// `xenon inspect` consumer would already be addressing that shape by.
#[test]
fn verify_document_finds_a_real_duplicate_cnvpr_id_on_the_correct_slide() {
    let original = corpus_pptx("three-slides.pptx");
    let slide2_name = "ppt/slides/slide2.xml";
    let original_slide2 = read_text_member(&original, slide2_name);
    let mutated_slide2 = inject_shapes(&original_slide2, DUP_ID_SHAPES_XML);
    assert_ne!(mutated_slide2, original_slide2);

    let derived_bytes =
        with_replaced_members(&original, &[(slide2_name, mutated_slide2.into_bytes())]);

    let expected_part = slide2_part_name(&derived_bytes);
    let expected_object_id = ObjectId::derive_shape_dup(&expected_part, 5, 1);

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    assert_eq!(report.document.slide_count, 3);
    // A sibling round wired the `checks` filter and made skipped_detectors[]
    // always name the two genuinely-unimplemented classes (overflow,
    // autofit-mismatch), independent of any filter -- duplicate-id and
    // font-substitution both have real detectors and ran, so neither
    // appears here.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented".to_string(),
            "autofit-mismatch:not_implemented".to_string()
        ],
    );

    let dup: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::DuplicateId)
        .collect();
    assert_eq!(
        dup.len(),
        1,
        "exactly one duplicate cNvPr id was authored (the second shape's own occurrence): {:?}",
        report.diagnostics
    );
    let d = dup[0];
    assert_eq!(d.severity, Severity::Warning);
    assert_eq!(
        d.slide, 2,
        "the duplicated cNvPr id lives on ppt/slides/slide2.xml, presentation-order slide 2"
    );
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.errors, 0);
    assert_eq!(
        d.object_id, expected_object_id,
        "object_id must be the exact ObjectId::derive_shape_dup the real lift pass itself \
         assigned the duplicate shape, not a fabricated or unrelated id"
    );

    let detail = d
        .detail
        .as_ref()
        .expect("duplicate-id always carries detail");
    assert_eq!(detail_int(detail, "cnvpr_id"), 5);
    assert_eq!(detail_int(detail, "ordinal"), 1);
    assert_eq!(detail_str(detail, "suffix"), ":dup1");

    assert!(
        d.hint.is_none(),
        "Appendix E's own quick-reference card: duplicate-id's hint action is none"
    );
}

/// The multi-duplicate case: three shapes sharing one `cNvPr@id` produce
/// two `DuplicateId` records (the 2nd and 3rd occurrences), with ordinals
/// `1` then `2` in that order -- proving the ordinal reconstruction is
/// keyed per `cnvpr_id` within the part, not just "how many DuplicateId
/// diagnostics has this part produced so far".
#[test]
fn verify_document_assigns_increasing_ordinals_to_each_further_duplicate_occurrence() {
    let original = corpus_pptx("three-slides.pptx");
    let slide2_name = "ppt/slides/slide2.xml";
    let original_slide2 = read_text_member(&original, slide2_name);
    let mutated_slide2 = inject_shapes(&original_slide2, TRIPLE_DUP_ID_SHAPES_XML);
    assert_ne!(mutated_slide2, original_slide2);

    let derived_bytes =
        with_replaced_members(&original, &[(slide2_name, mutated_slide2.into_bytes())]);

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    let mut dup: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::DuplicateId)
        .collect();
    assert_eq!(
        dup.len(),
        2,
        "three occurrences of one cnvpr_id => two DuplicateId records: {:?}",
        report.diagnostics
    );
    dup.sort_by_key(|d| d.object_id);
    let ordinals: Vec<i64> = dup
        .iter()
        .map(|d| detail_int(d.detail.as_ref().expect("detail present"), "ordinal"))
        .collect();
    let mut sorted_ordinals = ordinals.clone();
    sorted_ordinals.sort_unstable();
    assert_eq!(
        sorted_ordinals,
        vec![1, 2],
        "ordinals must be 1 and 2 (never both 1, never 1 and 3): {ordinals:?}"
    );
    for d in &dup {
        let detail = d.detail.as_ref().expect("detail present");
        assert_eq!(detail_int(detail, "cnvpr_id"), 9);
        let ordinal = detail_int(detail, "ordinal");
        assert_eq!(detail_str(detail, "suffix"), format!(":dup{ordinal}"));
    }
}

/// Negative proof: the real, unmutated `three-slides.pptx` fixture (no
/// authored `cNvPr@id` collisions anywhere in it) produces zero
/// `DuplicateId` diagnostics -- the same clean-fixture baseline
/// `xenon_core::verify`'s own module tests already pin for this exact
/// file's diagnostics as a whole, checked here specifically for the one
/// class this round wires, so a future change that made the detector
/// fire on ordinary, non-duplicated ids would be caught here even if it
/// happened to net out to the same *total* diagnostic count some other
/// way.
#[test]
fn verify_document_reports_no_duplicate_id_on_a_real_clean_fixture() {
    let bytes = corpus_pptx("three-slides.pptx");
    let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
    assert!(report.diagnostics.is_empty());
    let dup_count = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::DuplicateId)
        .count();
    assert_eq!(
        dup_count, 0,
        "a clean fixture must report no duplicate-id findings"
    );
}
