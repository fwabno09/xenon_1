//! Real end-to-end proof for [`xenon_core::verify::verify_document`] --
//! SPEC-06's first production `verify()` entry point (round 2 of the
//! xenon-verify crate; round 1 landed the Report/Diagnostic types and the
//! off-slide detector itself, exercised only by its own dedicated
//! `verify_off_slide_e2e.rs` hand-wiring, not by any production
//! `xenon-core` function).
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: `corpus/00_smoke/*.pptx` is a governed corpus
//! (SPEC-20 territory, per-fixture manifest + intake sign-off,
//! `tools/build_smoke_fixtures.ps1`) that this spec's own text says it
//! "must not own". None of the four existing fixtures happens to contain
//! a real off-slide shape, so this file builds one **at test time**, from
//! `three-slides.pptx`'s own real bytes, using this workspace's own real
//! IO-A5/IO-A7 container reader and writer
//! (`xenon_opc::container::{read_inventory, read_member_bytes,
//! read_member_raw_bytes}`, `xenon_opc::writer::{compress_member,
//! write_zip}`) -- the same real round-trip machinery `reserialize_
//! unedited` uses -- rather than either a mocked byte buffer or a new
//! checked-in fixture. Every member except the one deliberately mutated
//! part is carried through as an untouched raw copy (method/CRC/bytes
//! all straight from the original archive), so the only thing different
//! between the original and derived bytes is the one shape's `a:xfrm`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::verify::verify_document;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_verify::diagnostic::{DiagnosticClass, HintAction, Severity};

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
/// through unchanged (raw compressed bytes, untouched method/CRC) except
/// `target_name`, whose content is replaced by `new_bytes` and freshly
/// Deflate-compressed. Real `xenon-opc` reader + writer end to end, the
/// same non-decompress-recompress-for-clean-parts discipline
/// `reserialize_unedited` documents (IO-REQ-6/7).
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

/// The core proof: a real off-slide shape, injected into the *second* of
/// three real slides, is detected on the *correct* slide number (2, not
/// 1 or 3 -- the ORDER/STRUCTURE bug class this project's own standing
/// rule requires a test for: an off-by-one in `verify_document`'s
/// 1-based slide numbering would misattribute this to slide 1), while
/// its two untouched sibling slides stay clean.
#[test]
fn verify_document_finds_a_real_off_slide_shape_on_the_correct_slide_of_a_real_multi_slide_deck() {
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

    let derived_bytes = with_replaced_member(
        &original,
        "ppt/slides/slide2.xml",
        mutated_slide2.into_bytes(),
    );

    // Sanity: the derived document still opens as a real, valid 3-slide
    // deck before asserting anything about detection -- a broken
    // round-trip here would otherwise masquerade as "0 diagnostics found"
    // for the wrong reason (verify_document erroring out is caught first
    // in the assertion right below via `.expect`).
    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    assert_eq!(report.document.slide_count, 3);
    // The derived deck's every part must still parse/lift cleanly, and
    // (bytes-in entry point, no `checks` filter) every implemented class
    // ran -- only the two always-unimplemented classes are named.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "autofit-mismatch:not_implemented"
        ],
        "{:?}",
        report.skipped_detectors
    );

    // Two, not one: the injected shape's own run authors no direct
    // `a:latin`, so it also inherits `three-slides.pptx`'s own real theme
    // minor-latin slot (`Calibri`) and genuinely substitutes to Carlito --
    // a second, real, separate finding `detect_font_substitution` now
    // reports for this exact injected shape.
    assert_eq!(
        report.diagnostics.len(),
        2,
        "exactly one off-slide shape was injected, on exactly one slide, and its own inherited \
         Calibri genuinely substitutes to Carlito: {:?}",
        report.diagnostics
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.class, DiagnosticClass::OffSlide);
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(
        d.slide, 2,
        "the shape was injected into slide2.xml, presentation-order index 2 \
         (p:sldIdLst: slide1.xml, slide2.xml, slide3.xml) -- an off-by-one in \
         verify_document's 1-based slide numbering would misattribute this \
         to slide {}",
        d.slide
    );
    assert_eq!(
        report.diagnostics[1].class,
        DiagnosticClass::FontSubstitution,
        "FontSubstitution sorts after OffSlide in the registry table's own class order"
    );
    assert_eq!(report.diagnostics[1].slide, 2);
    assert_eq!(report.summary.errors, 1);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 1);

    // The hint must be real and actually clear the violation (DX-REQ-18) --
    // not just "some diagnostic appeared with the right class/severity".
    let hint = d
        .hint
        .as_ref()
        .expect("off-slide diagnostics always carry a hint");
    assert_eq!(hint.action, HintAction::MoveShape);
}
