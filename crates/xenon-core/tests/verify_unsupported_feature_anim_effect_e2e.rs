//! SPEC-06's `unsupported-feature` registry row (spec06.tex: "construct
//! carried opaque/approximated (SPEC-15 grid, SPEC-05 RN-REQ-1a/1b,
//! SPEC-08 AC-REQ-4/6)"), wired end to end against real `.pptx` bytes
//! for its `p:animEffect@filter` sub-case (AC-REQ-4/6) only -- reached
//! through the *production* entry points `xenon_core::verify::
//! verify_document` and `Engine::verify`, not by calling
//! `xenon_anim::node::compile_timing` or the detector helper directly.
//!
//! The SPEC-15 grid and SPEC-05 RN-REQ-1a/1b (image-poster) sub-cases of
//! the same registry row are out of scope here -- see
//! `xenon_core::verify`'s own `collect_unsupported_anim_effects` doc
//! comment for exactly what this slice covers.
//!
//! **Why this file builds its own deck instead of using
//! `corpus/00_smoke/anim-timing.pptx` as-is.** That shipped fixture's two
//! `p:animEffect` elements use `filter="fade"` and `filter="wipe(left)"`
//! -- both inside `effects_set_v0` (typed), so neither exercises the
//! *opaque* branch this class actually reports on. The deck here is
//! therefore the real `tools/fixture-src/00_smoke/minimal` package with
//! **one part substituted**: `ppt/slides/slide1.xml` -- the same
//! single-part-substitution construction
//! `tests/verify_collision_reading_order_e2e.rs` already uses for its own
//! `collision`/`reading-order` decks.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::writer::{compress_member, write_zip};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Severity};
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every member of `tools/fixture-src/00_smoke/minimal` except
/// `ppt/slides/slide1.xml`, the one part these tests rewrite.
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

/// One real shape (`p:cNvPr id="2"`), animated by a single
/// `p:animEffect` whose `filter="spiral"` -- the spec's own worked
/// "exotic effect" example (spec08.tex AC-TC-2: "spiral exotic effect ->
/// opaque + unsupported-feature") -- and nothing else. `spiral` is not
/// one of `effects_set_v0`'s five base names (`fade`/`slide`/`wipe`/
/// `blinds`/`barn`), so this must classify opaque and, because
/// `p:spTgt@spid="2"` resolves to a real shape, produce exactly one
/// `unsupported-feature` diagnostic.
const SLIDE_WITH_EXOTIC_ANIM_EFFECT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Exotic"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="1000000"/><a:ext cx="2000000" cy="1000000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p><a:endParaRPr lang="en-US"/></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot">
          <p:childTnLst>
            <p:seq concurrent="1" nextAc="seek">
              <p:cTn id="2" dur="indefinite" nodeType="mainSeq">
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="3" fill="hold">
                      <p:stCondLst><p:cond delay="indefinite"/></p:stCondLst>
                      <p:childTnLst>
                        <p:animEffect transition="in" filter="spiral">
                          <p:cBhvr>
                            <p:cTn id="4" dur="500"/>
                            <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
                          </p:cBhvr>
                        </p:animEffect>
                      </p:childTnLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
              <p:prevCondLst>
                <p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>
              </p:prevCondLst>
              <p:nextCondLst>
                <p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>
              </p:nextCondLst>
            </p:seq>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:tnLst>
  </p:timing>
</p:sld>
"#;

/// The same shape and `p:timing` skeleton, but `filter="fade"` --
/// `effects_set_v0`'s own first base name, strictly typed. The real
/// negative case: an authored, real `p:animEffect` must NOT, by itself,
/// produce an `unsupported-feature` diagnostic.
const SLIDE_WITH_TYPED_ANIM_EFFECT_ONLY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Typed"/>
          <p:cNvSpPr/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1000000" y="1000000"/><a:ext cx="2000000" cy="1000000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p><a:endParaRPr lang="en-US"/></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot">
          <p:childTnLst>
            <p:seq concurrent="1" nextAc="seek">
              <p:cTn id="2" dur="indefinite" nodeType="mainSeq">
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="3" fill="hold">
                      <p:stCondLst><p:cond delay="indefinite"/></p:stCondLst>
                      <p:childTnLst>
                        <p:animEffect transition="in" filter="fade">
                          <p:cBhvr>
                            <p:cTn id="4" dur="500"/>
                            <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
                          </p:cBhvr>
                        </p:animEffect>
                      </p:childTnLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
              <p:prevCondLst>
                <p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>
              </p:prevCondLst>
              <p:nextCondLst>
                <p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>
              </p:nextCondLst>
            </p:seq>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:tnLst>
  </p:timing>
</p:sld>
"#;

// ---------------------------------------------------------------------
// 1. The opaque case: a real exotic-filter animEffect against a real
//    shape produces a real unsupported-feature diagnostic.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_an_exotic_anim_effect_filter() {
    let pptx = build_pptx_with_slide1(SLIDE_WITH_EXOTIC_ANIM_EFFECT);
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);
    // No `checks` filter (bytes-in entry point) and no unusable detector
    // input -- only the two always-unimplemented classes are named.
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "font-substitution:not_implemented"
        ],
        "{:?}",
        report.skipped_detectors
    );

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(found.len(), 1, "{found:?}");
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        slide1_shape(2),
        "the diagnostic must be addressed to the real animated shape (cNvPr id 2)"
    );
    assert!(
        d.message.contains("spiral"),
        "message should name the unsupported filter: {:?}",
        d.message
    );

    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 1);
}

// ---------------------------------------------------------------------
// 2. The negative case: only in-set (typed) animation effects produce
//    NO unsupported-feature diagnostic.
// ---------------------------------------------------------------------

#[test]
fn verify_document_stays_silent_for_a_typed_anim_effect() {
    let pptx = build_pptx_with_slide1(SLIDE_WITH_TYPED_ANIM_EFFECT_ONLY);
    let report = verify_document(&pptx).expect("verify");
    assert!(
        of_class(&report, DiagnosticClass::UnsupportedFeature).is_empty(),
        "a typed (effects_set_v0) animEffect must not report unsupported-feature: {:?}",
        report.diagnostics
    );
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 0);
    assert!(report.diagnostics.is_empty());
}

// ---------------------------------------------------------------------
// 3. The frozen `Engine::verify` surface carries it too.
// ---------------------------------------------------------------------

#[test]
fn engine_verify_json_carries_the_unsupported_feature_class_for_the_same_deck() {
    let pptx = build_pptx_with_slide1(SLIDE_WITH_EXOTIC_ANIM_EFFECT);
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine.verify("{}").expect("verify must answer");

    assert_eq!(
        json.matches("\"class\":\"unsupported-feature\"").count(),
        1,
        "report_json: {json}"
    );
    assert!(json.contains("\"severity\":\"info\""));

    // Byte-for-byte identical to the bytes-in entry point, so the two
    // paths cannot drift.
    let direct = verify_document(&pptx).expect("verify").to_json_string();
    assert_eq!(json, direct);
}
