//! End-to-end proof (CO-REQ-8 / spec13.tex test plan: "manifest CI
//! validation (schema + hash match)"): every real fixture checked into
//! `corpus/` today validates cleanly -- correct CO-REQ-8 schema, sha256
//! matching the actual `.pptx` bytes on disk, `id`/`bucket` fields matching
//! where the manifest actually lives, and no orphaned file on any side
//! (fixture-with-no-manifest, manifest-with-no-fixture, or expectation
//! sidecar with neither).
//!
//! This is a real integration test against the real corpus directory
//! shipped in this repo -- not a synthetic fixture -- exercising the
//! exact same `corpus/**/*.pptx` + `*.manifest.json` pairs the rest of
//! the engine's own test suites (`crates/xenon-core/tests/render_e2e.rs`,
//! `font_conformance*.rs`) already build on.
//!
//! Scope note: this file's name says `00_smoke` for historical reasons --
//! it walks the whole corpus root, and has since `corpus/07_i18n` was
//! added. That second bucket is why the count-based assertion this test
//! used to carry is now an exhaustive id list: the corpus grew from four
//! fixtures to eight without this test ever running in CI to notice
//! (Gaps.md §10 -- this crate is not a workspace member, so
//! `cargo test --workspace` never compiled it; the
//! `corpus-manifest-check` job in `.github/workflows/ci.yml` is what runs
//! it now).

use std::path::PathBuf;

use xenon_corpus::corpus::validate_corpus_root;

fn corpus_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
}

/// Every fixture id expected to validate cleanly, in sorted order.
///
/// Deliberately an exhaustive list rather than a bare count: a count tells
/// you the corpus changed size but not which fixture appeared or vanished,
/// and the failure message from a mismatched count is far less useful than
/// a set diff when someone adds a bucket. Growing the corpus is a
/// deliberate act; so is updating this list.
const EXPECTED_FIXTURE_IDS: &[&str] = &[
    // `anim-media` was the one growth this list ever missed: the fixture
    // and its manifest landed with the media_deps round (`corpus:
    // anim-media.pptx`, commit a114ac3) without this line, so the
    // corpus-manifest-check job was red from that commit until the
    // end-conditions round added it here -- caught precisely because that
    // later round had to re-run this gate to verify its own anim-timing
    // manifest edit. The fixture itself was always deliberate; only this
    // registration was missing.
    "00_smoke/anim-media",
    "00_smoke/anim-timing",
    "00_smoke/ascii-text",
    "00_smoke/minimal",
    "00_smoke/one-title",
    "00_smoke/priv-audit-sentinel",
    "00_smoke/three-slides",
    "07_i18n/txt-gly-cyrillic-uppercase-baseline",
    "07_i18n/txt-gly-latin-digits-baseline",
    "07_i18n/txt-gly-missing-glyph-notdef-baseline",
];

#[test]
fn every_corpus_fixture_validates_against_its_manifest() {
    let (ok, errors) = validate_corpus_root(&corpus_root());
    assert!(
        errors.is_empty(),
        "corpus/ has manifest validation errors:\n{}",
        errors.join("\n")
    );

    let mut ids: Vec<&str> = ok.iter().map(|f| f.summary.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids, EXPECTED_FIXTURE_IDS,
        "validated fixture set changed; update EXPECTED_FIXTURE_IDS deliberately if the corpus grew"
    );
}
