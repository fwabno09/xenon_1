//! Real end-to-end proof for [`xenon_core::verify::verify_document`]'s
//! round-3 addition: mapping `xenon_model::diag::Diagnostic::
//! BrokenReference` (already computed, package-wide, at `Package::open`
//! time) into a `DiagnosticClass::BrokenReference` taxonomy record --
//! `xenon_core::verify::map_broken_reference`'s own doc comment names the
//! detection/reporting split; this file only exercises the public
//! `verify_document` entry point.
//!
//! **Why this file perturbs a real corpus fixture's bytes rather than
//! checking in a new one**: the same SPEC-20-governance reason
//! `verify_document_e2e.rs`'s own top-of-file doc comment already gives
//! for the off-slide detector's own real-file proof. A genuinely dangling
//! relationship is authored **at test time** into `three-slides.pptx`'s
//! own real `ppt/slides/_rels/slide2.xml.rels` and/or
//! `ppt/_rels/presentation.xml.rels` bytes, using this workspace's own
//! real IO-A5/IO-A7 container reader/writer -- every untouched member
//! carried through as a raw copy, only the one deliberately mutated rels
//! part recompressed.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::verify::verify_document;
use xenon_opc::container::{read_inventory, read_member_bytes, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_verify::diagnostic::{DiagnosticClass, HintAction, Severity};
use xenon_verify::json::JsonValue;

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
/// replaced and freshly Deflate-compressed -- the same real
/// `xenon-opc` reader + writer recipe `verify_document_e2e.rs`'s own
/// `with_replaced_member` already establishes, generalized to replace
/// more than one member in a single archive rebuild (this file's richer
/// tests mutate two independent rels parts at once).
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

/// One real, on-slide shape lifted at a deliberately off-slide offset --
/// the same block `verify_document_e2e.rs` already proves lifts and
/// detects correctly, duplicated here (this crate's own established
/// "small, genuinely-shared-in-spirit-only helper duplicated per call
/// site" pattern -- see `crate::presentation::SLIDE_LAYOUT_REL_SUFFIX`'s
/// own doc comment for the same precedent) since Rust test binaries don't
/// share code across separate `tests/*.rs` files without a `tests/common`
/// module this crate does not otherwise have.
const OFF_SLIDE_SHAPE_XML: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="TextBox 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="-2000000" y="914400"/><a:ext cx="6096000" cy="1143000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>pushed off slide</a:t></a:r></a:p></p:txBody></p:sp>"#;

fn inject_off_slide_shape(slide_xml: &str) -> String {
    let marker = "<p:grpSpPr/>";
    assert_eq!(
        slide_xml.matches(marker).count(),
        1,
        "expected exactly one empty <p:grpSpPr/> to anchor the injected shape after: {slide_xml}"
    );
    slide_xml.replacen(marker, &format!("{marker}{OFF_SLIDE_SHAPE_XML}"), 1)
}

fn detail_str<'a>(pairs: &'a [(String, JsonValue)], key: &str) -> &'a str {
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, JsonValue::Str(s))) => s,
        other => panic!("expected string detail {key:?}, got {other:?}"),
    }
}

/// The core proof, a single dangling edge: `slide2.xml`'s own real
/// `p:sldLayout` relationship target is broken (points at a slideLayout
/// part that does not exist). Everything about the resulting single
/// record is checked structurally, not just its presence: class,
/// severity (the v1.9/rationale `warning` reading, not the older
/// class-registry table's `error`), the correct slide number (2 -- an
/// off-by-one here would misattribute this to slide 1 or 3, the same bug
/// class `verify_document_e2e.rs`'s own off-slide test guards), the full
/// `detail` field set, and a mechanically-actionable `fix_reference`
/// hint.
#[test]
fn verify_document_finds_a_real_broken_slide_layout_reference_on_the_correct_slide() {
    let original = corpus_pptx("three-slides.pptx");
    let rels_name = "ppt/slides/_rels/slide2.xml.rels";
    let original_rels = read_text_member(&original, rels_name);
    assert_eq!(
        original_rels.matches("slideLayout1.xml").count(),
        1,
        "fixture assumption: slide2 has exactly one real slideLayout target"
    );
    let mutated_rels = original_rels.replace(
        "../slideLayouts/slideLayout1.xml",
        "../slideLayouts/slideLayoutMissing.xml",
    );
    assert_ne!(mutated_rels, original_rels, "the rewrite must change bytes");

    let derived_bytes = with_replaced_members(&original, &[(rels_name, mutated_rels.into_bytes())]);

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    // Isolation: breaking one slide's *layout* rel must not perturb
    // slide_order() (which only ever resolves p:sldIdLst -> slide edges,
    // a different relationship entirely) or wake up the off-slide
    // detector.
    assert_eq!(report.document.slide_count, 3);
    // No `checks` filter (bytes-in entry point) -- every implemented
    // class ran, so only the two always-unimplemented classes are named.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "autofit-mismatch:not_implemented"
        ]
    );

    assert_eq!(
        report.diagnostics.len(),
        1,
        "exactly one dangling edge was authored: {:?}",
        report.diagnostics
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.class, DiagnosticClass::BrokenReference);
    assert_eq!(
        d.severity,
        Severity::Warning,
        "Appendix E's v1.9 example + its own \"Severity policy rationale\" section both say \
         broken-reference is warning severity, overriding spec06.tex's older class-registry table"
    );
    assert_eq!(
        d.slide, 2,
        "the dangling edge lives on ppt/slides/slide2.xml, presentation-order slide 2"
    );
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.errors, 0);

    let detail = d
        .detail
        .as_ref()
        .expect("broken-reference always carries detail");
    assert_eq!(detail_str(detail, "kind"), "layout");
    assert_eq!(detail_str(detail, "mode"), "dangling_id");
    assert_eq!(detail_str(detail, "rel_id"), "rId1");
    assert_eq!(
        detail_str(detail, "target"),
        "../slideLayouts/slideLayoutMissing.xml"
    );

    let hint = d.hint.as_ref().expect("fix_reference hint always present");
    assert_eq!(hint.action, HintAction::FixReference);
    assert_eq!(
        hint.params,
        vec![("rel_id".to_string(), JsonValue::str("rId1"))]
    );
}

/// ORDER/STRUCTURE proof: a broken-reference finding (from the
/// `package.diagnostics()` loop) and an off-slide finding (from the
/// per-slide geometry loop) on the **same** slide must both survive in
/// the same report, in the documented class-enum sort order
/// (`DiagnosticClass::OffSlide` sorts before `DiagnosticClass::
/// BrokenReference` -- the registry table's own row order). A bug where
/// either loop assigned to `diagnostics` (`= vec![...]`) instead of
/// pushing/extending into the shared list would silently drop one of the
/// two findings; this test would catch it as `len() == 1`, not 2.
#[test]
fn verify_document_reports_a_broken_reference_and_an_off_slide_finding_on_the_same_slide_in_class_order(
) {
    let original = corpus_pptx("three-slides.pptx");

    let slide2_xml = read_text_member(&original, "ppt/slides/slide2.xml");
    let mutated_slide2 = inject_off_slide_shape(&slide2_xml);
    assert_ne!(mutated_slide2, slide2_xml);

    let rels_name = "ppt/slides/_rels/slide2.xml.rels";
    let original_rels = read_text_member(&original, rels_name);
    let mutated_rels = original_rels.replace(
        "../slideLayouts/slideLayout1.xml",
        "../slideLayouts/slideLayoutMissing.xml",
    );
    assert_ne!(mutated_rels, original_rels);

    let derived_bytes = with_replaced_members(
        &original,
        &[
            ("ppt/slides/slide2.xml", mutated_slide2.into_bytes()),
            (rels_name, mutated_rels.into_bytes()),
        ],
    );

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    // Still two, not three: the injected shape's own run authors no direct
    // `a:latin`, so in isolation it would inherit `three-slides.pptx`'s own
    // real theme minor-latin slot (`Calibri`) and genuinely substitute to
    // Carlito (`engine_verify_e2e.rs`'s own analogous, layout-intact
    // injection documents exactly that finding) -- but *this* test also
    // dangles slide2's own `slideLayout` relationship, and
    // `detect_font_substitution`'s own theme lookup walks that identical
    // layout->master->theme rel chain to build the run's `FontScheme`
    // (same as a real render would, `crate::render`'s own `font_scheme`
    // construction). With the layout unresolvable, that chain breaks
    // before ever reaching a theme, `font_scheme` degrades to
    // `FontScheme::default()`, the run's own `typeface` resolves to `None`
    // (no direct `a:latin`, no theme slot to inherit either), and the
    // detector correctly abstains -- there is nothing left to compare the
    // (unknown) request against, so asserting a substitution would
    // fabricate one. The one dangling rel silences font-substitution as
    // an honest side effect of blocking its own only input, not a
    // detector bug.
    assert_eq!(
        report.diagnostics.len(),
        2,
        "the off-slide shape and the dangling layout rel must both be reported, and nothing \
         else (see this test's own doc comment for why font-substitution stays silent here): {:?}",
        report.diagnostics
    );
    assert_eq!(report.diagnostics[0].class, DiagnosticClass::OffSlide);
    assert_eq!(report.diagnostics[0].slide, 2);
    assert_eq!(
        report.diagnostics[1].class,
        DiagnosticClass::BrokenReference
    );
    assert_eq!(report.diagnostics[1].slide, 2);
    assert_eq!(report.summary.errors, 1);
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.infos, 0);
}

/// ORDER/STRUCTURE proof, the multi-source case: two independent dangling
/// edges from two different source parts (one on a real slide part, one
/// document-level on `ppt/presentation.xml` itself) both survive and are
/// each attributed to their own correct, *distinct* slide number -- not
/// just "a broken-reference diagnostic appeared" but that the per-source
/// `slide_of_part` lookup inside the same `package.diagnostics()` loop
/// does not collapse or overwrite one finding's slide attribution with
/// the other's (a plausible bug: hardcoding one shared `slide` value, or
/// a loop that only keeps the last pushed record).
#[test]
fn verify_document_attributes_two_independent_broken_references_to_their_own_distinct_slides() {
    let original = corpus_pptx("three-slides.pptx");

    let slide_rels_name = "ppt/slides/_rels/slide2.xml.rels";
    let original_slide_rels = read_text_member(&original, slide_rels_name);
    let mutated_slide_rels = original_slide_rels.replace(
        "../slideLayouts/slideLayout1.xml",
        "../slideLayouts/slideLayoutMissing.xml",
    );
    assert_ne!(mutated_slide_rels, original_slide_rels);

    let pres_rels_name = "ppt/_rels/presentation.xml.rels";
    let original_pres_rels = read_text_member(&original, pres_rels_name);
    assert_eq!(
        original_pres_rels.matches("slideMaster1.xml").count(),
        1,
        "fixture assumption: presentation.xml has exactly one real slideMaster target"
    );
    let mutated_pres_rels = original_pres_rels.replace(
        "slideMasters/slideMaster1.xml",
        "slideMasters/slideMasterMissing.xml",
    );
    assert_ne!(mutated_pres_rels, original_pres_rels);

    let derived_bytes = with_replaced_members(
        &original,
        &[
            (slide_rels_name, mutated_slide_rels.into_bytes()),
            (pres_rels_name, mutated_pres_rels.into_bytes()),
        ],
    );

    let report = verify_document(&derived_bytes).expect("verify the derived, still-valid deck");
    // Neither dangling edge is a p:sldIdLst entry, so slide_order() (and
    // therefore slide_count/the off-slide loop) stays fully unaffected --
    // isolation check, same reasoning as the single-edge test above.
    assert_eq!(report.document.slide_count, 3);

    assert_eq!(
        report.diagnostics.len(),
        2,
        "two independent dangling edges were authored, on two different source parts: {:?}",
        report.diagnostics
    );
    // Report::set_diagnostics sorts by slide first: the document-level
    // (slide 0) presentation.xml finding must sort before the slide-2
    // finding.
    let doc_level = &report.diagnostics[0];
    let slide2_level = &report.diagnostics[1];
    assert_eq!(doc_level.class, DiagnosticClass::BrokenReference);
    assert_eq!(
        doc_level.slide, 0,
        "ppt/presentation.xml itself is not any one slide -- document-level, per Appendix E's \
         own \"0 = document-level\" convention"
    );
    let doc_detail = doc_level
        .detail
        .as_ref()
        .expect("broken-reference always carries detail");
    assert_eq!(detail_str(doc_detail, "rel_id"), "rId1");
    assert_eq!(
        detail_str(doc_detail, "target"),
        "slideMasters/slideMasterMissing.xml"
    );

    assert_eq!(slide2_level.class, DiagnosticClass::BrokenReference);
    assert_eq!(slide2_level.slide, 2);
    let slide2_detail = slide2_level
        .detail
        .as_ref()
        .expect("broken-reference always carries detail");
    assert_eq!(detail_str(slide2_detail, "rel_id"), "rId1");
    assert_eq!(
        detail_str(slide2_detail, "target"),
        "../slideLayouts/slideLayoutMissing.xml"
    );

    // Distinct object_ids: both findings share the literal rel_id "rId1"
    // (each on its own source part), so if `object_id` were derived from
    // `rel_id` alone instead of `ObjectId::derive_part(source)`, this
    // would collapse the two into the same id.
    assert_ne!(doc_level.object_id, slide2_level.object_id);
}
