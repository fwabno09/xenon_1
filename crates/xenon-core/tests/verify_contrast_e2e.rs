//! SPEC-06's `contrast`/min-size registry row (DX-A3), reached end to end
//! through the *production* entry point `xenon_core::verify::
//! verify_document` -- not by calling `xenon_verify::contrast::
//! detect_contrast` directly. `detect_contrast` itself was already real
//! and fully tested (`xenon-verify/src/contrast.rs`'s own `#[cfg(test)]`
//! module), but nothing in production ever called it before this round;
//! this file is the real-file proof that it is now actually wired.
//!
//! **Why this file builds its own deck instead of using a corpus fixture
//! as-is**, the same reason `tests/verify_collision_reading_order_e2e.rs`
//! already gives for its own pair-shape decks: every `corpus/00_smoke`
//! fixture's one real shape authors no `a:rPr/a:solidFill` at all, so none
//! of them can exercise a *scored* (as opposed to abstained-or-silent)
//! contrast finding. The deck here is the real
//! `tools/fixture-src/00_smoke/minimal` package with **one part
//! substituted**: `ppt/slides/slide1.xml` -- the identical single-part-
//! substitution construction `verify_collision_reading_order_e2e.rs` and
//! `verify_unsupported_feature_anim_effect_e2e.rs` both already use.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::writer::{compress_member, write_zip};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Severity};
use xenon_verify::json::JsonValue;
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every member of `tools/fixture-src/00_smoke/minimal` except
/// `ppt/slides/slide1.xml`, the one part these tests rewrite -- the same
/// list `verify_collision_reading_order_e2e.rs`'s own `OTHER_MEMBERS`
/// already uses for the identical base package.
const OTHER_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/theme/theme1.xml",
];

/// The real `minimal` package with `slide1_xml` substituted for its own
/// (empty-`p:spTree`) slide.
fn build_pptx_with_slide1(slide1_xml: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        slide1_xml.as_bytes(),
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// The identity `xenon-model` derives for a slide-1 shape with
/// `p:cNvPr@id = cnvpr_id`.
fn slide1_shape(cnvpr_id: u32) -> ObjectId {
    ObjectId::derive_shape("/ppt/slides/slide1.xml", cnvpr_id)
}

fn of_class(report: &Report, class: DiagnosticClass) -> Vec<&Diagnostic> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.class == class)
        .collect()
}

fn detail(d: &Diagnostic, key: &str) -> JsonValue {
    d.detail
        .as_ref()
        .and_then(|v| v.iter().find(|(k, _)| k == key))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| panic!("detail {key:?} missing from {d:?}"))
}

/// One real shape (`p:cNvPr id="2"`), `a:noFill` (so the walk falls
/// through to the real slide background -- `minimal`'s own theme resolves
/// `lt1`/`bg1` to opaque white and neither its master nor layout authors
/// a `p:bg`, so the total-default white applies), one real run with a
/// direct `a:rPr/a:solidFill` of `#B9B9B9` at `sz="1200"` (12pt, so
/// DX-REQ-9's 4.5:1 normal-text threshold applies, not the 3:1 large-text
/// one) -- the identical color pair/size `xenon_verify::contrast`'s own
/// `low_contrast_text_is_flagged_as_a_contrast_warning_with_appendix_e_shaped_detail`
/// test already pins to a real ratio_x100 of 196, comfortably under 450.
const SLIDE_LOW_CONTRAST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Faint"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="914400" y="914400"/><a:ext cx="4000000" cy="1000000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US" sz="1200"><a:solidFill><a:srgbClr val="B9B9B9"/></a:solidFill></a:rPr><a:t>Hard to read</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

/// The same shape, position, and size, but the run's own direct color is
/// opaque black (`#000000`) against the same real white slide
/// background -- a real, comfortably-compliant 21:1 pair.
const SLIDE_COMPLIANT_CONTRAST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Legible"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="914400" y="914400"/><a:ext cx="4000000" cy="1000000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US" sz="1200"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:rPr><a:t>Easy to read</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

// ---------------------------------------------------------------------
// 1. A real low-contrast run produces a real, correctly-shaped Contrast
//    warning through the production verify_document entry point.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_a_real_low_contrast_text_run_as_a_contrast_warning() {
    let pptx = build_pptx_with_slide1(SLIDE_LOW_CONTRAST);
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);
    // No `checks` filter (bytes-in entry point) and no unusable detector
    // input -- only the two always-unimplemented classes are named.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "autofit-mismatch:not_implemented"
        ],
        "{:?}",
        report.skipped_detectors
    );

    let found = of_class(&report, DiagnosticClass::Contrast);
    assert_eq!(found.len(), 1, "{found:?}");
    let d = found[0];
    assert_eq!(d.severity, Severity::Warning);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        slide1_shape(2),
        "the diagnostic must be addressed to the real faint-text shape (cNvPr id 2)"
    );
    assert_eq!(detail(d, "fg"), JsonValue::str("#B9B9B9"));
    assert_eq!(detail(d, "bg"), JsonValue::str("#FFFFFF"));
    assert_eq!(detail(d, "ratio_x100"), JsonValue::Int(196));
    assert_eq!(detail(d, "threshold_x100"), JsonValue::Int(450));
    assert_eq!(detail(d, "wcag"), JsonValue::str("AA-normal-text"));
    assert!(
        d.message.contains("4.50"),
        "message should name the real threshold: {:?}",
        d.message
    );

    // The run authors no direct `a:latin`, so it also inherits the
    // `minimal` fixture's own real theme minor-latin slot (`Calibri`) and
    // genuinely substitutes to Carlito -- a second, real, separate
    // finding `detect_font_substitution` now reports alongside contrast.
    assert_eq!(
        of_class(&report, DiagnosticClass::FontSubstitution).len(),
        1
    );
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 1);
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 2);
}

// ---------------------------------------------------------------------
// 2. The real negative case: comfortably-compliant contrast produces NO
//    Contrast diagnostic at all.
// ---------------------------------------------------------------------

#[test]
fn verify_document_stays_silent_for_a_real_compliant_contrast_run() {
    let pptx = build_pptx_with_slide1(SLIDE_COMPLIANT_CONTRAST);
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);
    assert!(
        of_class(&report, DiagnosticClass::Contrast).is_empty(),
        "a real 21:1 black-on-white run must never be flagged: {:?}",
        report.diagnostics
    );
    // Not diagnostic-free overall: this run also authors no direct
    // `a:latin`, so it inherits the `minimal` fixture's own real theme
    // minor-latin slot (`Calibri`) and genuinely substitutes to Carlito --
    // a real, separate, non-contrast finding this exact deck always
    // carries, asserted directly rather than papered over by a blanket
    // empty-diagnostics check (same posture `engine_verify_e2e.rs`'s own
    // analogous `ascii-text.pptx` test already takes).
    assert_eq!(
        of_class(&report, DiagnosticClass::FontSubstitution).len(),
        1
    );
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 1);
}
