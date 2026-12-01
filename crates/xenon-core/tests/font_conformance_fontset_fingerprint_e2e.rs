//! FONT-REQ-1's own requirement, verbatim (`specs/spec16.tex`): "Every
//! conformance result records the FontSet fingerprint (LR-REQ-26)."
//! `tools/registry.csv`'s own LR-REQ-26 row names `envelope tests` as
//! that requirement's `test_family` -- this file is that family: it
//! proves the real, public `verify_document` entry point (the exact
//! function `xenon_core::engine::Engine::verify` calls) carries a real
//! computed fingerprint in its `determinism_envelope.fontset_fp` field,
//! not the long-standing `"unset"` placeholder that field carried before
//! this file existed. `xenon_core::fonts`'s own unit tests already prove
//! the fingerprint *computation* itself
//! (`fingerprint_is_deterministic_for_the_same_engine_only_set` and its
//! neighbors, plus `engine_only_fontset_fingerprint_is_a_real_lowercase_
//! sha256_hex_string` and its neighbors) -- this file's job is narrower
//! and different: proving that computed value actually *reaches* a real
//! `Report` through the real production call path, over real corpus
//! fixtures, not merely that the function producing it works correctly
//! when called directly in isolation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::fonts::{engine_only_fontset_fingerprint, FontSet};
use xenon_core::verify::verify_document;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(bucket: &str, name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join(bucket).join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {bucket}/{name}: {e}"))
}

/// FONT-REQ-1/LR-REQ-26, the core claim: a real `verify_document` report
/// over a real fixture carries a real SHA-256 hex fingerprint in
/// `determinism_envelope.fontset_fp` -- not `"unset"` -- and that value is
/// exactly [`FontSet::default_engine_only`]'s own independently-computed
/// fingerprint, not merely something hash-shaped that happens to differ.
#[test]
fn verify_document_report_carries_the_real_engine_only_fontset_fingerprint() {
    let bytes = corpus_pptx("00_smoke", "ascii-text.pptx");
    let report = verify_document(&bytes).expect("verify a real, well-formed deck");
    let fp = &report.determinism_envelope.fontset_fp;

    assert_ne!(
        fp, "unset",
        "the real fingerprint must have replaced the old placeholder"
    );
    assert_eq!(
        fp.len(),
        64,
        "a SHA-256 hex fingerprint is exactly 64 lowercase hex characters: {fp:?}"
    );
    assert!(
        fp.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "fingerprint must be lowercase hex only: {fp:?}"
    );

    // Must equal a fully independent recomputation via
    // `FontSet::default_engine_only` directly -- not just "looks
    // hash-shaped", but provably the same content-addressed value.
    let expected = FontSet::default_engine_only().fingerprint;
    assert_eq!(fp, &expected);

    // And must equal the cached accessor `verify_document`'s own
    // production code path actually calls.
    assert_eq!(fp, engine_only_fontset_fingerprint());
}

/// LR-INV-2 determinism, applied to this one envelope field specifically:
/// two independent `verify_document` calls over the same input bytes must
/// report the identical fingerprint, not merely two equal-looking but
/// separately-recomputed hashes that happened to agree once.
#[test]
fn fontset_fingerprint_is_identical_across_repeated_verify_document_calls_lr_req_26() {
    let bytes = corpus_pptx("00_smoke", "ascii-text.pptx");
    let first = verify_document(&bytes)
        .expect("verify")
        .determinism_envelope
        .fontset_fp;
    let second = verify_document(&bytes)
        .expect("verify")
        .determinism_envelope
        .fontset_fp;
    assert_eq!(first, second);
}

/// FONT-REQ-1(b): the conformance FontSet is `engine-only`. Two different,
/// unrelated real fixtures must report the exact same fingerprint, since
/// the FontSet's fingerprint depends only on which font *files* are
/// activated -- always this engine's own fixed sixteen bundled Croscore
/// files today (no `p:embeddedFont` ingestion call site exists yet
/// anywhere in this workspace, and host fonts are off by default) -- never
/// on the document's own content. A fingerprint that varied per document
/// would be a real FONT-REQ-1(b)/LR-REQ-24 regression: it would mean some
/// document-dependent input was silently leaking into what is supposed to
/// be a fixed, engine-only, per-process constant.
#[test]
fn fontset_fingerprint_is_identical_across_two_different_real_fixtures() {
    let ascii = corpus_pptx("00_smoke", "ascii-text.pptx");
    let three_slides = corpus_pptx("00_smoke", "three-slides.pptx");
    let a = verify_document(&ascii)
        .expect("verify")
        .determinism_envelope
        .fontset_fp;
    let b = verify_document(&three_slides)
        .expect("verify")
        .determinism_envelope
        .fontset_fp;
    assert_eq!(
        a, b,
        "the engine-only FontSet fingerprint must not vary by document"
    );
}
