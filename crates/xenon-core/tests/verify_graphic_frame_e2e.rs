//! SPEC-01's own "Edge cases (normative outcomes)" table (`specs/
//! spec01.tex`: "GraphicFrame with unknown graphic URI -> framed;
//! internals opaque -> unsupported-feature info / DM-REQ-8") and SPEC-17's
//! own asset-class table's "Charts/SmartArt" row (`specs/spec17.tex`:
//! "framed placeholder / verbatim / unsupported-feature info"), wired end
//! to end against real `.pptx` bytes through the *production* entry point
//! `xenon_core::verify::verify_document` -- not by calling
//! `xenon_core::verify::collect_graphic_frame_diagnostics` or
//! `xenon_core::shape_kind::slide_unrecognized_graphic_frames` directly.
//!
//! Before this addition, zero `DiagnosticClass::UnsupportedFeature`
//! emission anywhere in this codebase ever named a `p:graphicFrame`: a
//! chart (or any other graphic-data kind this codebase does not decompose)
//! resolved bounds and round-tripped its bytes silently, with no
//! report-side trail distinguishing it from a modeled `a:tbl` table.
//!
//! **Why this file builds its own synthetic decks for two of its three
//! cases instead of only reusing a real `Test_Examples` file.** A chart's
//! own `a:graphicData@uri` and a genuinely-foreign vendor URI are both
//! well-formed-but-unrecognized graphic data as far as this reader is
//! concerned -- the classifier under test
//! (`xenon_core::shape_kind::slide_unrecognized_graphic_frames`) never
//! looks past that one attribute, so a hand-authored deck exercises the
//! exact same code path a real chart-bearing file does, and additionally
//! lets this file assert the "genuinely foreign URI" branch, which no real
//! file in this project's local `Test_Examples/` corpus is known to
//! exercise (vendor extensions this codebase has never seen are, by
//! definition, not common). The synthetic decks reuse the real
//! `tools/fixture-src/00_smoke/minimal` package with **only
//! `ppt/slides/slide1.xml` substituted** -- unlike `tests/
//! verify_media_poster_e2e.rs`'s picture cases, a `p:graphicFrame` needs no
//! new media part, no new `[Content_Types].xml` extension, and no new
//! slide relationship (this reader never resolves a chart's own `c:chart
//! r:id`), so every other part of the real fixture is reused byte-for-byte
//! unchanged.
//!
//! **The third case is the real-world proof.** `Test_Examples/pptx/
//! poi_bar-chart.pptx` slide1's real "Chart 1" `p:graphicFrame`
//! (`a:graphicData uri=".../drawingml/2006/chart"><c:chart
//! r:id="rId2"/>`) is read directly, real bytes, no substitution at all --
//! see `test_examples_pptx_or_skip`'s own doc comment for why this
//! degrades to a loud, honest skip rather than a failure on a fresh
//! checkout that lacks the ad hoc, untracked, not-rights-cleared
//! `Test_Examples/` corpus (the identical helper `tests/render_e2e.rs`
//! already established, reproduced here rather than shared across
//! compilation units per this workspace's own standing test-file
//! convention).
//!
//! **Cases 3b/3c (added later).** `xenon_model::tree::GraphicFrame::table`'s
//! own doc comment already promised a diagnostic distinguishing a
//! table-URI frame that fails to parse from one that legitimately is not a
//! table at all; `xenon_core::verify::collect_malformed_table_diagnostics`
//! is the function that keeps that promise, and cases 3b/3c prove it here
//! the same way cases 1/2 prove `collect_graphic_frame_diagnostics` --
//! through `verify_document`, not a direct unit call. Case 3 itself
//! (originally the sole "table" case, asserting silence) is now built from
//! a genuinely well-formed `a:tbl` instead of the bare, child-less
//! `a:graphicData` its own original fixture always used -- that original
//! fixture was quietly a malformed-table frame all along, so it moved to
//! case 3b as the positive proof for the new detector rather than staying
//! a (now-incorrect) negative case for the old one.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::writer::{compress_member, write_zip};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Severity};
use xenon_verify::json::JsonValue;
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// See `tests/render_e2e.rs`'s identical helper for the full rationale
/// (ad hoc, untracked, not-rights-cleared local corpus -- `Test_Examples/
/// README.md`); reproduced here rather than imported since this workspace
/// keeps no shared test-only module across separate compilation units.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; \
             this test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// Every member of `tools/fixture-src/00_smoke/minimal` except
/// `ppt/slides/slide1.xml`, which each synthetic-deck test below
/// substitutes with its own graphic-frame-bearing slide.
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

/// One `p:graphicFrame` (`p:cNvPr id="2"`) naming `uri` as its
/// `a:graphicData@uri`, positioned at a real, exact `a:xfrm` -- the one
/// shape on this slide, so every `unsupported-feature` diagnostic in the
/// report can only be about it. No `a:graphic` child beyond `a:graphicData`
/// itself is authored -- this reader's own classifier
/// (`slide_unrecognized_graphic_frames`) never looks past the `uri`
/// attribute, so a chart's real `c:chart r:id` child is deliberately
/// omitted rather than fabricating a relationship this test does not need.
fn slide_with_one_graphic_frame(uri: &str) -> String {
    slide_with_one_graphic_frame_and_inner(uri, "")
}

/// [`slide_with_one_graphic_frame`]'s own generalization: `inner` is
/// `a:graphicData`'s own child markup (e.g. a real `a:tbl`), authored
/// verbatim between open/close tags instead of the self-closed element the
/// bare-URI case uses. An empty `inner` reproduces
/// [`slide_with_one_graphic_frame`]'s exact original markup byte-for-byte
/// (self-closed, no behavior change for any existing caller).
fn slide_with_one_graphic_frame_and_inner(uri: &str, inner: &str) -> String {
    let graphic_data = if inner.is_empty() {
        format!(r#"<a:graphicData uri="{uri}"/>"#)
    } else {
        format!(r#"<a:graphicData uri="{uri}">{inner}</a:graphicData>"#)
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr>
          <p:cNvPr id="2" name="Frame 1"/>
          <p:cNvGraphicFramePr/>
          <p:nvPr/>
        </p:nvGraphicFramePr>
        <p:xfrm>
          <a:off x="1524000" y="1397000"/>
          <a:ext cx="6096000" cy="4064000"/>
        </p:xfrm>
        <a:graphic>
          {graphic_data}
        </a:graphic>
      </p:graphicFrame>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#
    )
}

/// The real `minimal` package with only `ppt/slides/slide1.xml`
/// substituted -- every other part reused byte-for-byte (see this file's
/// own module doc comment for why a graphic frame needs no additional
/// part/relationship/content-type registration).
fn build_pptx_with_one_graphic_frame(uri: &str) -> Vec<u8> {
    build_pptx_with_one_graphic_frame_and_inner(uri, "")
}

/// [`build_pptx_with_one_graphic_frame`]'s own generalization, using
/// [`slide_with_one_graphic_frame_and_inner`] instead of
/// [`slide_with_one_graphic_frame`] -- see that function's own doc comment
/// for why an empty `inner` is byte-identical to the non-generalized form.
fn build_pptx_with_one_graphic_frame_and_inner(uri: &str, inner: &str) -> Vec<u8> {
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
        slide_with_one_graphic_frame_and_inner(uri, inner).as_bytes(),
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// The identity `xenon-model` derives for slide-1's `p:cNvPr id="2"`
/// graphic frame, on either synthetic deck (both use the identical id).
fn synthetic_frame_object_id() -> ObjectId {
    ObjectId::derive_shape("/ppt/slides/slide1.xml", 2)
}

const EXPECTED_GEOMETRY: GeometryEmu = GeometryEmu {
    x: 1_524_000,
    y: 1_397_000,
    cx: 6_096_000,
    cy: 4_064_000,
};

fn of_class(report: &Report, class: DiagnosticClass) -> Vec<&Diagnostic> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.class == class)
        .collect()
}

// ---------------------------------------------------------------------
// 1. A chart-classified graphic frame: feature="graphic:chart" -- the
//    real, spec-registered ECMA-376 URI this codebase can verify without
//    decoding anything.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_a_chart_graphic_frame() {
    let pptx =
        build_pptx_with_one_graphic_frame("http://schemas.openxmlformats.org/drawingml/2006/chart");
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "exactly one unsupported-feature diagnostic must name the chart \
         frame: {found:?}"
    );
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        synthetic_frame_object_id(),
        "the diagnostic must be addressed to the real chart-classified frame"
    );
    assert_eq!(
        d.geometry,
        Some(EXPECTED_GEOMETRY),
        "SPEC-01's own edge-case row requires the frame's real bounds, not \
         just its class"
    );
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![("feature".to_string(), JsonValue::str("graphic:chart"))],
        "a real, spec-registered chart URI must be named specifically, not \
         collapsed into the generic unrecognized bucket: {detail:?}"
    );
}

// ---------------------------------------------------------------------
// 2. A genuinely foreign/vendor graphic-data URI, never before seen by
//    this codebase: feature="graphic:unrecognized" -- naming a specific
//    sub-kind here would fabricate certainty the code does not have.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_a_genuinely_foreign_graphic_uri() {
    let pptx = build_pptx_with_one_graphic_frame("urn:vendor:totally-foreign-extension");
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(found.len(), 1, "{found:?}");
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.object_id, synthetic_frame_object_id());
    assert_eq!(d.geometry, Some(EXPECTED_GEOMETRY));
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            JsonValue::str("graphic:unrecognized")
        )]
    );
}

// ---------------------------------------------------------------------
// 3. The negative case: a genuinely well-formed table-classified graphic
//    frame must NOT produce this diagnostic -- a table is separately typed
//    content (`xenon_model::tree::Table`), not an unsupported feature.
// ---------------------------------------------------------------------

const REAL_TABLE_INNER: &str = r#"<a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl>"#;

#[test]
fn verify_document_stays_silent_for_a_well_formed_table_graphic_frame() {
    let pptx = build_pptx_with_one_graphic_frame_and_inner(
        "http://schemas.openxmlformats.org/drawingml/2006/table",
        REAL_TABLE_INNER,
    );
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");
    assert!(
        of_class(&report, DiagnosticClass::UnsupportedFeature).is_empty(),
        "a genuinely well-formed table-classified graphic frame must never \
         be reported by either detector: {:?}",
        report.diagnostics
    );
}

// ---------------------------------------------------------------------
// 3b/3c. The positive case this round adds: a graphic frame whose own
// `a:graphicData@uri` names the DrawingML table kind (so it is
// *recognized*, unlike cases 1/2 above) but whose `a:tbl` subtree cannot
// actually parse -- `xenon_model::tree::GraphicFrame::table`'s own doc
// comment (`crates/xenon-model/src/tree.rs`) already promised "a
// diagnostic ... marks the difference" for exactly this anomaly; before
// this round nothing did. Two real sub-cases:
//   3b. no `a:tbl` child at all (test 3's own original fixture, which
//       always was this case and was previously asserted silent);
//   3c. an `a:tbl` present but its `a:tblGrid` has zero `a:gridCol`
//       entries (nothing to lay a grid out with).
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_malformed_table_for_a_table_uri_frame_with_no_tbl_at_all() {
    let pptx =
        build_pptx_with_one_graphic_frame("http://schemas.openxmlformats.org/drawingml/2006/table");
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "a table-URI frame with no a:tbl child at all must be reported as \
         a malformed table, exactly once: {found:?}"
    );
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(d.object_id, synthetic_frame_object_id());
    assert_eq!(d.geometry, Some(EXPECTED_GEOMETRY));
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            JsonValue::str("graphic:table-malformed")
        )]
    );
}

#[test]
fn verify_document_reports_malformed_table_for_a_table_uri_frame_with_an_empty_grid() {
    let pptx = build_pptx_with_one_graphic_frame_and_inner(
        "http://schemas.openxmlformats.org/drawingml/2006/table",
        r#"<a:tbl><a:tblGrid/></a:tbl>"#,
    );
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "a table-URI frame whose a:tblGrid has zero a:gridCol entries must \
         be reported as a malformed table, exactly once: {found:?}"
    );
    let detail = found[0]
        .detail
        .as_ref()
        .expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            JsonValue::str("graphic:table-malformed")
        )]
    );
}

// ---------------------------------------------------------------------
// 4. Real-world proof: an actual chart-bearing deck, read directly, no
//    part substitution at all.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_a_real_chart_graphic_frame() {
    let Some(pptx) = test_examples_pptx_or_skip("poi_bar-chart.pptx") else {
        return;
    };
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "the real deck's own single 'Chart 1' graphic frame must produce \
         exactly one unsupported-feature diagnostic: {found:?}"
    );
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        ObjectId::derive_shape("/ppt/slides/slide1.xml", 2),
        "the real deck's own 'Chart 1' frame authors p:cNvPr id=\"2\""
    );
    assert_eq!(
        d.geometry,
        Some(GeometryEmu {
            x: 1_524_000,
            y: 1_397_000,
            cx: 6_096_000,
            cy: 4_064_000,
        }),
        "must be the real deck's own authored p:xfrm, not a fabricated \
         bound"
    );
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![("feature".to_string(), JsonValue::str("graphic:chart"))]
    );
}
