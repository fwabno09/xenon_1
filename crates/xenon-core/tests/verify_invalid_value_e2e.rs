//! Real end-to-end proof for [`xenon_core::verify::map_invalid_value`]:
//! the widened `DiagnosticClass::InvalidValue` taxonomy record, sourced
//! from a real upstream `xenon_model::diag::Diagnostic::InvalidValue` the
//! per-slide lift pass already pushes (`xenon_model::lift::build_sppr`'s
//! own `a:xfrm` typed-attribute trial, real since DM-A1 was first
//! implemented) but that, before this round, carried only a free-text
//! `detail` string and was never read past lift time by any production
//! `xenon-core` entry point -- `map_invalid_value`'s own doc comment
//! names the detection/reporting split, and Appendix E's own
//! `invalid-value` detail dictionary (`appendix/appE.tex:362-363`:
//! `attr`/`raw`/`handling` required, `clamped_to` required exactly when
//! `handling == "clamped"`) is what this file proves actually reaches a
//! caller of the *production* entry points, both the typed
//! [`verify_document`] and the JSON-string [`Engine::verify`] (App L's
//! own published surface).
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: the same SPEC-20-governance reason
//! `verify_broken_reference_e2e.rs`'s own top-of-file doc comment already
//! gives for its own dangling-rel proof, and `verify_duplicate_id_e2e.rs`
//! /`verify_placeholder_orphan_e2e.rs` already follow for their own
//! proofs. `three-slides.pptx`'s own real `ppt/slides/slide2.xml` (an
//! otherwise-empty slide -- one root `p:cNvPr id="1"` on the group shape
//! and nothing else) is mutated **at test time** to inject one real
//! `p:sp` shape whose authored `a:xfrm@rot="not-a-number"` is not an
//! `i32` -- a genuinely invalid attribute value, not a fabricated one,
//! using this workspace's own real IO-A5/IO-A7 container
//! reader/writer -- every untouched member carried through as a raw copy,
//! only the one deliberately mutated slide part recompressed (the
//! identical `with_replaced_members` recipe the sibling e2e files already
//! establish, duplicated here per this crate's own established "small,
//! genuinely-shared-in-spirit-only helper duplicated per call site"
//! pattern -- Rust test binaries don't share code across separate
//! `tests/*.rs` files without a `tests/common` module this crate does not
//! otherwise have).
//!
//! The real, *unmutated* fixture is the negative proof: `three-slides.pptx`
//! has no invalid attribute values anywhere in it, so it must produce zero
//! `InvalidValue` diagnostics -- proven directly against the real bytes,
//! no mutation involved for that half of the contract.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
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

/// One real, on-slide `p:sp` whose authored `a:xfrm@rot` is not an `i32`
/// -- `xfrm_attr_fields`'s own `parse_num::<i32>` trial fails on this
/// exact text, which makes the whole typed attribute set fail as a unit
/// (`xfrm_attr_fields` returns `None`), which is what makes this a
/// genuinely invalid value today, not a value this test merely asserts
/// should be invalid. Deliberately **not** a `p:ph` shape (an earlier
/// draft of this fixture used an invalid `p:ph@idx` instead, and tripped
/// a second, real `PlaceholderOrphan` diagnostic as a side effect --
/// `@type`'s ECMA default of `"body"` applies even when `@idx` fails to
/// parse, and a body placeholder that matches nothing on the real layout
/// is a genuine orphan, not a test bug -- so this fixture instead uses a
/// plain, non-placeholder shape to isolate the one class under test):
/// otherwise unremarkable (`noFill`, no text, no `p:nvPr/p:ph`) so a bug
/// that misattributed the diagnostic's `object_id`/slide/detail would be
/// visible on its own, not masked by some other class firing on the same
/// shape.
const INVALID_XFRM_ROT_SHAPE_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="42" name="Widget"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="not-a-number"><a:off x="914400" y="914400"/><a:ext cx="2000000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr></p:sp>"#;

fn inject_shapes(slide_xml: &str, shapes_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shapes after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{shapes_xml}"), 1)
}

fn detail_str<'a>(pairs: &'a [(String, JsonValue)], key: &str) -> &'a str {
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, JsonValue::Str(s))) => s,
        other => panic!("expected string detail {key:?}, got {other:?}"),
    }
}

fn detail_has_key(pairs: &[(String, JsonValue)], key: &str) -> bool {
    pairs.iter().any(|(k, _)| k == key)
}

/// Real presentation-order part name for `three-slides.pptx`'s own slide
/// 2, independently resolved through the exact same production lookup
/// [`xenon_core::verify::verify_package_cancellable`] itself uses
/// (`slide_part_names`) -- not a literal string guessed independent of
/// the real API, the same convention `verify_duplicate_id_e2e.rs`'s own
/// `slide2_part_name` establishes.
fn slide2_part_name(bytes: &[u8]) -> String {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(bytes, &opc_limits, &xml_limits).expect("open derived deck");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 3, "three-slides.pptx has three slide parts");
    names[1].clone()
}

/// The core positive proof: one real unparseable `a:xfrm@rot` on slide 2
/// produces exactly one real `DiagnosticClass::InvalidValue` record, with
/// the full Appendix E detail dictionary (`attr`/`raw`/`handling`
/// required, `clamped_to` correctly *absent* since this site never
/// clamps), `info` severity (Appendix E's own severity-policy rationale:
/// "the producer's bug, absorbed safely"), no hint (the quick-reference
/// card: `invalid-value`'s hint action is `none`), the correct slide
/// number, and an `object_id` that is the exact `ObjectId::derive_part`
/// value `map_invalid_value`'s own doc comment says a part-level anomaly
/// gets -- checked through both production entry points
/// ([`verify_document`]'s typed `Report` and [`Engine::verify`]'s
/// published JSON string), so this is a proof about the two contracts
/// external callers actually depend on, not an internal implementation
/// detail.
#[test]
fn verify_document_finds_a_real_invalid_xfrm_rot_on_the_correct_slide() {
    let original = corpus_pptx("three-slides.pptx");
    let slide2_name = "ppt/slides/slide2.xml";
    let original_slide2 = read_text_member(&original, slide2_name);
    let mutated_slide2 = inject_shapes(&original_slide2, INVALID_XFRM_ROT_SHAPE_XML);
    assert_ne!(mutated_slide2, original_slide2);

    let derived_bytes =
        with_replaced_members(&original, &[(slide2_name, mutated_slide2.into_bytes())]);

    let expected_part = slide2_part_name(&derived_bytes);
    let expected_object_id = ObjectId::derive_part(&expected_part);

    // --- typed entry point: verify_document ---
    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    assert_eq!(report.document.slide_count, 3);
    // Same fixed skipped_detectors[] every other wired-class e2e file
    // pins: only the two genuinely-unimplemented classes, independent of
    // this round's own change -- invalid-value and font-substitution both
    // now have real detectors and ran, so neither appears here.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented".to_string(),
            "autofit-mismatch:not_implemented".to_string()
        ],
    );

    let iv: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::InvalidValue)
        .collect();
    assert_eq!(
        iv.len(),
        1,
        "exactly one invalid a:xfrm@rot was authored: {:?}",
        report.diagnostics
    );
    let d = iv[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(
        d.slide, 2,
        "the invalid a:xfrm@rot lives on ppt/slides/slide2.xml, presentation-order slide 2"
    );
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.errors, 0);
    assert_eq!(
        d.object_id, expected_object_id,
        "object_id must be the exact ObjectId::derive_part value map_invalid_value's own doc \
         comment says a part-level anomaly gets, not a fabricated or shape-level id"
    );
    assert!(
        d.hint.is_none(),
        "Appendix E's own quick-reference card: invalid-value's hint action is none"
    );
    assert!(
        d.message
            .contains("a:xfrm with unparseable typed attributes; preserved unknown"),
        "message: {}",
        d.message
    );

    let detail = d
        .detail
        .as_ref()
        .expect("invalid-value always carries detail");
    assert_eq!(detail_str(detail, "attr"), "a:xfrm");
    assert_eq!(
        detail_str(detail, "raw"),
        "",
        "element-scoped anomaly: no single authored scalar is at fault"
    );
    assert_eq!(detail_str(detail, "handling"), "element_skipped");
    assert!(
        !detail_has_key(detail, "clamped_to"),
        "clamped_to must be absent (required only when handling is \"clamped\", \
         appendix/appE.tex:362-363): {detail:?}"
    );

    // --- published JSON-string entry point: Engine::verify ---
    let blobs = [Blob {
        name: "document",
        bytes: &derived_bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine.verify("{}").expect("verify with no checks filter");
    assert_eq!(
        json.matches("\"class\":\"invalid-value\"").count(),
        1,
        "report_json: {json}"
    );
    assert!(json.contains(r#""attr":"a:xfrm""#), "report_json: {json}");
    assert!(json.contains(r#""raw":"""#), "report_json: {json}");
    assert!(
        json.contains(r#""handling":"element_skipped""#),
        "report_json: {json}"
    );
    assert!(!json.contains("clamped_to"), "report_json: {json}");
    // The two entry points must agree byte-for-byte (same property the
    // sibling e2e files already pin for the pre-`checks` detectors).
    assert_eq!(json, report.to_json_string());
}

/// Negative proof: the real, unmutated `three-slides.pptx` fixture (no
/// authored invalid attribute values anywhere in it) produces zero
/// `InvalidValue` diagnostics -- checked here specifically for the one
/// class this round wires, so a future change that made the mapping pass
/// fire on ordinary, well-formed attributes would be caught here even if
/// it happened to net out to the same *total* diagnostic count some other
/// way.
#[test]
fn verify_document_reports_no_invalid_value_on_a_real_clean_fixture() {
    let bytes = corpus_pptx("three-slides.pptx");
    let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
    assert!(report.diagnostics.is_empty());
    let iv_count = report
        .diagnostics
        .iter()
        .filter(|d| d.class == DiagnosticClass::InvalidValue)
        .count();
    assert_eq!(
        iv_count, 0,
        "a clean fixture must report no invalid-value findings"
    );

    // Same negative proof through the published JSON-string entry point.
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the real, unmutated deck");
    let json = engine.verify("{}").expect("verify with no checks filter");
    assert!(
        !json.contains("\"class\":\"invalid-value\""),
        "report_json: {json}"
    );
}
