//! Real end-to-end proof that
//! `xenon_verify::coverage::check_emitted_diagnostics` (OOXML-REQ-4's
//! diagnostics-binding cross-check) genuinely holds against a real
//! `.pptx` pipeline run, not just synthetic `FixtureEmission` data.
//!
//! `xenon-verify`'s own `coverage.rs` module doc comment names the gap
//! this file closes, spelled out as the greppable constant
//! [`xenon_verify::coverage::OOXML_REQ_4_UNWIRED_PRODUCER`]: that crate's
//! dependency edge (`xenon-layout` + `sha2` only, per ARCH-REQ-1) means it
//! can never open a `.pptx` itself, so `check_emitted_diagnostics` has
//! only ever been driven by hand-typed `FixtureEmission` records -- both
//! in `xenon-verify`'s own `tests/coverage_grid_diag_binding.rs` and in
//! that same doc comment's description of the gap. `xenon-core` is named
//! there as the layer the real producer belongs in ("wiring it belongs in
//! `xenon-core`'s own test tier, where every other real-fixture
//! end-to-end test in this workspace already lives"); this file is that
//! wiring.
//!
//! The pipeline, all real: open the real `corpus/00_smoke/anim-timing.pptx`
//! fixture through the real `Engine::open` + `Engine::compile_timeline`
//! entry point -- the same one `crates/xenon-core/tests/compile_timeline_e2e.rs`
//! pins byte-for-byte -- parse the real returned IR JSON's `diagnostics[]`
//! array with `xenon_verify::coverage`'s own JSON parser (`parse_json`),
//! and hand the resulting classes to `check_emitted_diagnostics` as a
//! `FixtureEmission` built from a live pipeline run, not authored by hand.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_verify::coverage::{
    check_emitted_diagnostics, parse_grid, parse_json, FixtureEmission, Grid, JsonValue,
};

const ANIM_TIMING_FIXTURE_ID: &str = "00_smoke/anim-timing";
const ANIM_MEDIA_FIXTURE_ID: &str = "00_smoke/anim-media";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_bytes(name: &str) -> Vec<u8> {
    let path = workspace_root().join("corpus").join("00_smoke").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

fn open_fixture(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("fixture opens")
}

fn load_grid() -> Grid {
    let path = workspace_root().join("tools").join("coverage-grid.json");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    parse_grid(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

/// Pull every `diagnostics[].class` string out of a real
/// `Engine::compile_timeline` IR JSON document, using `xenon-verify`'s own
/// hand-rolled JSON parser -- the exact tool a real corpus-run producer
/// would use to turn pipeline output into a [`FixtureEmission`]. Order
/// preserved, duplicates kept: a `FixtureEmission` is a record of a run,
/// not a set.
fn diagnostic_classes_from_ir_json(ir_json: &str) -> Vec<String> {
    let doc = parse_json(ir_json).unwrap_or_else(|e| panic!("parse IR JSON: {e}\n{ir_json}"));
    let diagnostics = doc
        .get("diagnostics")
        .and_then(JsonValue::as_array)
        .unwrap_or_else(|| panic!("IR JSON has no diagnostics[] array: {ir_json}"));
    diagnostics
        .iter()
        .map(|d| {
            d.get("class")
                .and_then(JsonValue::as_str)
                .unwrap_or_else(|| {
                    panic!("diagnostic entry missing string \"class\": {ir_json}")
                })
                .to_string()
        })
        .collect()
}

/// The deliverable: run both of the real grid row's fixtures through the
/// real `Engine::compile_timeline` pipeline, build a [`FixtureEmission`]
/// for each from what it *actually* emitted (parsed out of the real IR
/// JSON, not a hand-typed literal), and prove `check_emitted_diagnostics`
/// calls the real `animation-timing-and-transitions` grid row fully
/// `verified` -- not `not_observed`, the honest-unknown bucket every claim
/// sits in today because no real corpus-run producer exists anywhere else
/// in this workspace (see
/// [`xenon_verify::coverage::OOXML_REQ_4_UNWIRED_PRODUCER`]). The row
/// cites two fixtures (`00_smoke/anim-timing`, `00_smoke/anim-media` --
/// `tools/coverage-grid.json`'s own `fixtures` array), so `not_observed`
/// only clears when both, not just one, have a real emission on record.
#[test]
fn real_pipeline_run_verifies_the_animation_timing_grid_row() {
    let anim_timing_bytes = corpus_bytes("anim-timing.pptx");
    let mut anim_timing_engine = open_fixture(&anim_timing_bytes);

    // Presentation-order slide index 1 is the animated slide (the
    // fixture's p:sldIdLst is deliberately reversed in file order -- see
    // compile_timeline_e2e.rs's own doc comment); this is a genuine
    // pipeline call, not a stub or a pre-baked string.
    let anim_timing_ir_json = anim_timing_engine
        .compile_timeline(1)
        .expect("slide index 1 is in range and compiles");

    let anim_timing_classes = diagnostic_classes_from_ir_json(&anim_timing_ir_json);
    // Sanity anchor on the real run, independent of the cross-check below:
    // compile_timeline_e2e.rs pins this fixture's exact two diagnostics
    // byte-for-byte as part of the full IR JSON. If a future xenon-anim
    // change silently stopped emitting either one, this assertion (not
    // the cross-check assertion further down) is what should catch it
    // first, and with a clearer message about which layer regressed.
    assert_eq!(
        anim_timing_classes,
        vec![
            "unsupported-feature".to_string(),
            "broken-reference".to_string()
        ],
        "real IR JSON diagnostics[] for anim-timing.pptx slide 1 changed shape: {anim_timing_ir_json}"
    );
    let anim_timing_class_refs: Vec<&str> =
        anim_timing_classes.iter().map(String::as_str).collect();
    let anim_timing_emission =
        FixtureEmission::new(ANIM_TIMING_FIXTURE_ID, &anim_timing_class_refs);

    let anim_media_bytes = corpus_bytes("anim-media.pptx");
    let mut anim_media_engine = open_fixture(&anim_media_bytes);

    // Presentation-order slide index 0 is the media-triggering slide --
    // compile_timeline_e2e.rs's own
    // `compile_timeline_populates_media_deps_for_a_resolvable_and_a_broken_media_reference`
    // pins this fixture's exact single `broken-reference` diagnostic (the
    // dangling `p:audio` relationship; the resolvable `p:video` produces
    // none) as part of the full IR JSON.
    let anim_media_ir_json = anim_media_engine
        .compile_timeline(0)
        .expect("slide index 0 is in range and compiles");
    let anim_media_classes = diagnostic_classes_from_ir_json(&anim_media_ir_json);
    assert_eq!(
        anim_media_classes,
        vec!["broken-reference".to_string()],
        "real IR JSON diagnostics[] for anim-media.pptx slide 0 changed shape: {anim_media_ir_json}"
    );
    let anim_media_class_refs: Vec<&str> = anim_media_classes.iter().map(String::as_str).collect();
    let anim_media_emission = FixtureEmission::new(ANIM_MEDIA_FIXTURE_ID, &anim_media_class_refs);

    let grid = load_grid();
    let result = check_emitted_diagnostics(&grid, &[anim_timing_emission, anim_media_emission]);

    assert_eq!(
        result.violations,
        Vec::<String>::new(),
        "a real pipeline run that emitted a claimed class must not be reported as a defect: {:?}",
        result.violations
    );
    assert_eq!(
        result.not_observed,
        Vec::<String>::new(),
        "supplying a real emission for both of the row's fixtures must clear not_observed entirely: {:?}",
        result.not_observed
    );
    assert_eq!(
        result.verified.len(),
        2,
        "expected exactly two verified row/fixture pairs from the real run: {:?}",
        result.verified
    );
    for verified_entry in &result.verified {
        assert!(
            verified_entry.contains("animation-timing-and-transitions"),
            "every verified entry must name the real grid row: {:?}",
            result.verified
        );
    }
    assert!(
        result.verified[0].contains(ANIM_TIMING_FIXTURE_ID),
        "the first verified entry must name the anim-timing fixture id: {:?}",
        result.verified
    );
    assert!(
        result.verified[1].contains(ANIM_MEDIA_FIXTURE_ID),
        "the second verified entry must name the anim-media fixture id: {:?}",
        result.verified
    );
}
