//! SPEC-06 first slice, wired end to end against a real file: real
//! `.pptx` bytes -> `xenon-model` lift -> `xenon-layout` geometry
//! resolution -> `xenon-verify`'s off-slide detector -> a `Report`
//! envelope. No production `xenon-core` function calls into
//! `xenon-verify` yet (see this crate's own `Cargo.toml` comment on the
//! new dependency) -- this test *is* that first wiring, exercised against
//! `corpus/00_smoke/ascii-text.pptx` (already independently verified,
//! shape-by-shape, by `render_e2e.rs`'s own real-world-fixture tests)
//! rather than only synthetic `ResolvedRect` values.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::presentation::slide_size_emu;
use xenon_core::render::slide_part_names;
use xenon_layout::geometry::{resolve_shape_rects, ResolvedRect};
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_verify::json::JsonValue;
use xenon_verify::off_slide::detect_off_slide;
use xenon_verify::report::{DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report};
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

/// Real lift + geometry resolution for `ascii-text.pptx`'s one slide,
/// shared by both tests below.
fn ascii_text_slide_rects_and_slide_size() -> (Vec<ResolvedRect>, i64, i64) {
    let bytes = corpus_pptx("ascii-text.pptx");
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(&bytes, &opc_limits, &xml_limits).expect("open ascii-text.pptx");

    let (slide_cx, slide_cy) = slide_size_emu(&package, &xml_limits).expect("sldSz present");
    // Independently confirmed against the fixture's own authored XML
    // (tools/fixture-src/00_smoke/ascii-text/ppt/presentation.xml):
    // `<p:sldSz cx="12192000" cy="6858000"/>`.
    assert_eq!((slide_cx, slide_cy), (12_192_000, 6_858_000));

    let slide_names = slide_part_names(&package);
    assert_eq!(slide_names, vec!["/ppt/slides/slide1.xml".to_string()]);

    let part = package.part(&slide_names[0]).expect("slide1 part present");
    let tree = part.xml(&xml_limits).expect("slide1 is well-formed");

    let mut diags = Vec::new();
    let lifted = lift_part(tree, &slide_names[0], &mut diags)
        .expect("lift is infallible for this fixture")
        .expect("slide1 has a cSld/spTree spine");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let rects = resolve_shape_rects(&lifted.tree);
    // Independently confirmed against the same fixture's authored XML:
    // one TextBox with an explicit a:xfrm (off 914400,914400, ext
    // 6096000,1143000) -- the exact box `render_e2e.rs`'s own real-world
    // fixture test already pins for this same file.
    assert_eq!(rects.len(), 1, "exactly one xfrm-bearing shape: {rects:?}");
    assert_eq!(rects[0].off_x, 914_400);
    assert_eq!(rects[0].off_y, 914_400);
    assert_eq!(rects[0].ext_cx, 6_096_000);
    assert_eq!(rects[0].ext_cy, 1_143_000);

    (rects, slide_cx, slide_cy)
}

#[test]
fn real_fixture_shape_is_on_slide_zero_off_slide_diagnostics_and_a_clean_report_assembles() {
    let (rects, slide_cx, slide_cy) = ascii_text_slide_rects_and_slide_size();

    let findings = detect_off_slide(&rects, slide_cx, slide_cy, 1);
    assert!(
        findings.is_empty(),
        "a real, well-formed, fully-on-slide fixture must not false-positive: {findings:?}"
    );

    // IO-REQ-23's real input fingerprint, independently recomputed here --
    // a fresh `sha2::Sha256` call over the same fixture bytes
    // `ascii_text_slide_rects_and_slide_size` already opened `Package::
    // open` with -- rather than a hardcoded placeholder, so this report
    // envelope matches what `xenon_core::verify::verify_package` itself
    // now produces (see `crate::verify`'s own doc comment).
    let expected_sha256: String = {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(corpus_pptx("ascii-text.pptx"));
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };

    // Assemble a real Report envelope around the (empty) findings -- this
    // proves the detector-to-envelope wiring end to end, not just the
    // detector alone in isolation.
    let mut report = Report::new(
        env!("CARGO_PKG_VERSION").to_string(),
        DeterminismEnvelope {
            engine: env!("CARGO_PKG_VERSION").to_string(),
            fontset_fp: "unset".to_string(),
            coverage_version: "0.1".to_string(),
            tolerances_version: "unset".to_string(),
        },
        DocumentInfo {
            slide_count: 1,
            kind: "pptx",
            sha256: expected_sha256.clone(),
        },
        Oracles {
            semantic: OracleSection::not_run("not_implemented"),
            geometry: OracleSection::not_run("not_implemented"),
            perceptual: OracleSection::not_run("raster:false"),
        },
    );
    report.set_diagnostics(findings);
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert!(report.diagnostics.is_empty());
    let json = report.to_json_string();
    assert!(json.starts_with("{\"report_version\":\"0.1\""));
    assert!(
        json.contains(&format!("\"sha256\":\"{expected_sha256}\"")),
        "document.sha256 must be the real IO-REQ-23 fingerprint of this \
         fixture's own input bytes, not a placeholder: {json}"
    );
}

#[test]
fn real_fixture_shape_pushed_off_slide_is_detected_and_its_own_hint_fixes_it() {
    // Same real lift/geometry pipeline as above, then the *resolved*
    // rect (not the fixture's own XML) is deliberately perturbed to
    // prove the detector fires on this real shape's real id/geometry,
    // and that the emitted hint's own dx actually clears the violation
    // -- not just that some plausible-looking diagnostic appears.
    let (mut rects, slide_cx, slide_cy) = ascii_text_slide_rects_and_slide_size();
    let real_id = rects[0].id;
    rects[0].off_x = -500_000; // shift the real shape off the left edge

    let findings = detect_off_slide(&rects, slide_cx, slide_cy, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].object_id, real_id);

    let hint = findings[0].hint.as_ref().expect("hint present");
    let dx = match hint.params.iter().find(|(k, _)| k == "dx").map(|(_, v)| v) {
        Some(JsonValue::Int(n)) => *n,
        other => panic!("expected an integer dx param, got {other:?}"),
    };
    let fixed = ResolvedRect {
        off_x: rects[0].off_x + dx,
        ..rects[0]
    };
    assert!(
        detect_off_slide(&[fixed], slide_cx, slide_cy, 1).is_empty(),
        "the hint's own dx must clear the violation on this real shape"
    );
}
