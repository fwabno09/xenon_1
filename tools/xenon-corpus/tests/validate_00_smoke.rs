//! End-to-end proof (CO-REQ-8 / spec13.tex test plan: "manifest CI
//! validation (schema + hash match)"): every real fixture checked into
//! `corpus/00_smoke` today validates cleanly -- correct CO-REQ-8 schema,
//! sha256 matching the actual `.pptx` bytes on disk, `id`/`bucket` fields
//! matching where the manifest actually lives, and no orphaned file on
//! either side (fixture-with-no-manifest or manifest-with-no-fixture).
//!
//! This is a real integration test against the real corpus directory
//! shipped in this repo -- not a synthetic fixture -- exercising the
//! exact same `corpus/00_smoke/*.pptx` + `*.manifest.json` pairs the rest
//! of the engine's own test suites (`crates/xenon-core/tests/render_e2e.rs`
//! etc.) already build on.

use std::path::PathBuf;

use xenon_corpus::corpus::validate_corpus_root;

fn corpus_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
}

#[test]
fn every_00_smoke_fixture_validates_against_its_manifest() {
    let (ok, errors) = validate_corpus_root(&corpus_root());
    assert!(
        errors.is_empty(),
        "corpus/00_smoke has manifest validation errors:\n{}",
        errors.join("\n")
    );

    let ids: Vec<&str> = ok.iter().map(|f| f.summary.id.as_str()).collect();
    for expected in [
        "00_smoke/minimal",
        "00_smoke/one-title",
        "00_smoke/three-slides",
        "00_smoke/ascii-text",
    ] {
        assert!(
            ids.contains(&expected),
            "missing validated fixture {expected:?}; got {ids:?}"
        );
    }
    assert_eq!(
        ids.len(),
        4,
        "expected exactly the 4 known 00_smoke fixtures (update this test deliberately if the \
         corpus grows); got {ids:?}"
    );
}
