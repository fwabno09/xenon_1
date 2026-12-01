//! `Engine::verify`.

use super::*;

/// Real end-to-end proof of `Engine::verify` on a real, single-slide
/// `.pptx`: the whole SPEC-06 report, pinned as an exact string. Exact,
/// not `.contains`, because the report's *field order* is itself the
/// contract ("Report assembly order (normative)": envelope, document,
/// summary, oracles in fixed order; oracle sections appended
/// semantic->geometry->perceptual) and no JSON library exists in this
/// workspace to guarantee that order for us -- the same posture
/// `model_view_meta_reports_exact_json_for_three_slide_fixture` above
/// and `crate::error::XnError::record`'s own field-order tests already
/// take.
///
/// **Not diagnostic-free** (updated this round, was `_for_a_real_
/// clean_fixture` before `detect_font_substitution` existed): this
/// fixture's own real theme names `Calibri` as its minor-latin slot,
/// and its one real run authors no direct `a:latin` of its own, so it
/// genuinely inherits and substitutes to Carlito -- the exact same
/// real finding `crate::verify`'s own module tests
/// (`verify_document_real_ascii_text_fixture_reports_its_real_calibri_
/// substitution`) already pin for `verify_document` directly; this
/// test is the proof that `Engine::verify`'s separate call path
/// reaches the identical byte-for-byte record, `diagnostic_id` and all
/// -- not just an equivalent-looking one. The pinned `diagnostic_id`/
/// `object_id` hex below are copied verbatim from a real, passing run
/// of this exact test (DX-REQ-19/SPEC-01 §5.1's own formulas, not
/// hand-guessed).
///
/// This report is also the honest scope line in machine-readable
/// form: all three oracle sections `not_run` with a real reason, never
/// a fabricated `ran`; `fontset_fp` is now the real FONT-REQ-1/
/// LR-REQ-26 fingerprint (`crate::fonts::engine_only_fontset_fingerprint`),
/// pinned below exactly as computed, not `"unset"` any more.
/// `document.sha256`
/// is the real IO-REQ-23 fingerprint of this fixture's own input
/// bytes -- independently recomputed here via a fresh `sha2::Sha256`
/// call over the same bytes `open_real_fixture` reads (not just
/// trusted from `Package::input_sha256`, the same "recompute, don't
/// just trust" posture `fonts.rs`'s own pin tests already take), so a
/// wrong-hash regression (e.g. hashing something other than the raw
/// input, or a stale/truncated digest) would actually fail this
/// assertion rather than surviving behind a non-`"unset"` sanity
/// check. `skipped_detectors[]` names the two classes
/// ([`crate::verify`]'s own `UNIMPLEMENTED_CLASSES`) this report does
/// *not* speak for -- see [`Engine::verify`]'s doc comment.
#[test]
fn engine_verify_reports_the_exact_spec06_report_json_for_a_real_clean_fixture() {
    let fixture_bytes = fs::read(corpus_path("ascii-text.pptx")).expect("read fixture");
    let expected_sha256: String = {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(&fixture_bytes);
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };

    let mut engine = open_real_fixture("ascii-text.pptx");
    let json = engine
        .verify("{}")
        .expect("verify a real, well-formed deck");
    assert_eq!(
        json,
        format!(
            concat!(
                r#"{{"report_version":"0.1","engine":"0.1.0","#,
                r#""determinism_envelope":{{"engine":"0.1.0","fontset_fp":"25e7ae2bcdc3e280837a7414d53e2e2dfbd3f55d6ca2d2b0d4d70e92dddb164e","#,
                r#""coverage_version":"0.1","tolerances_version":"unset"}},"#,
                r#""document":{{"slide_count":1,"kind":"pptx","sha256":"{expected_sha256}"}},"#,
                r#""summary":{{"errors":0,"warnings":0,"infos":1,"abstentions":0,"truncated":false}},"#,
                r#""oracles":{{"semantic":{{"status":"not_run","reason":"not_implemented:2/42 (sem-10 placeholder-orphan, sem-11 duplicate-id wired; invalid-value channel live, its enumerated checks not)"}},"#,
                r#""geometry":{{"status":"not_run","reason":"not_implemented"}},"#,
                r#""perceptual":{{"status":"not_run","reason":"raster:false"}}}},"#,
                r#""skipped_detectors":["overflow:not_implemented","autofit-mismatch:not_implemented"],"#,
                r#""diagnostics":[{{"diagnostic_id":"e57433f1398e8c42384b09b99e039ce9","#,
                r#""class":"font-substitution","severity":"info","slide":1,"#,
                r#""object_id":"5329802510274a490de252469825e827","#,
                r#""geometry":{{"x":914400,"y":914400,"cx":6096000,"cy":1143000}},"#,
                r#""message":"Calibri substituted with metric-compatible Carlito","#,
                r#""detail":{{"layout_affecting":false,"metric_compatible":true,"#,
                r#""reason":"not_in_fontset","requested":"Calibri","used":"Carlito"}},"#,
                r#""hint":{{"action":"embed_font","hints_version":"0.1","#,
                r#""params":{{"family":"Calibri"}}}}}}],"risk_notes":[]}}"#
            ),
            expected_sha256 = expected_sha256
        )
    );
}

/// A second, differently-shaped real fixture (3 slides, not 1) —
/// guards against `document.slide_count` inside the report being a
/// constant rather than the real presentation-order count
/// `Engine::slide_count` independently reports. The trailing
/// `slide_count` re-read is App. L C.6.4's "Never mutates" in its one
/// currently-checkable form: the `Engine` is still a usable, readable
/// document after `verify` has run over it.
#[test]
fn engine_verify_reports_the_real_slide_count_for_a_real_three_slide_fixture() {
    let mut engine = open_real_fixture("three-slides.pptx");
    assert_eq!(engine.slide_count(), 3);
    let json = engine
        .verify("{}")
        .expect("verify a real, well-formed deck");
    assert!(
        json.contains(r#""document":{"slide_count":3,"#),
        "report must carry the real slide count: {json}"
    );
    assert_eq!(engine.slide_count(), 3);
}

/// `Engine::verify` must be the *same* run as the free function, not a
/// parallel re-implementation that could drift: byte-for-byte equal
/// report JSON from both entry points on the same real document. This
/// is what makes `crate::verify`'s own existing tests transitively
/// load-bearing for the `Engine` method too.
#[test]
fn engine_verify_matches_verify_document_byte_for_byte_on_the_same_real_document() {
    let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    let via_engine = engine.verify("{}").expect("verify through the Engine");
    let via_free_fn = crate::verify::verify_document(&bytes)
        .expect("verify through the bytes-in entry point")
        .to_json_string();
    assert_eq!(via_engine, via_free_fn);
}

/// API-REQ-28's "Unknown JSON option fields are ignored": a caller
/// spelling out every `VerifyOptions` field this slice still does not
/// honor (`raster`, `reference`, `tolerances_version` -- see
/// `Engine::verify`'s doc comment) must get the exact same report as
/// `{}`. `checks` is deliberately **not** in this list any more: it
/// is now honored for real, so an `engine_verify_*` test naming it
/// here would assert the opposite of the current, correct behavior --
/// see `checks_limited_to_collision_reports_only_collision_and_names_
/// every_other_class_filtered` (`tests/verify_checks_filter_e2e.rs`)
/// for that field's own coverage instead.
#[test]
fn engine_verify_ignores_every_not_yet_honored_option_field() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let baseline = engine.verify("{}").expect("baseline verify");
    let with_opts = engine
        .verify(r#"{"raster":true,"reference":{"blob_names":[]},"tolerances_version":"0.1"}"#)
        .expect("options this slice ignores must not fail the call");
    assert_eq!(baseline, with_opts);
}

/// SPEC-07 Security ("every argument validated pre-dispatch") and
/// App. L C.6.4's `E_INVALID_ARG` row: an `opts_json` that is not one
/// well-formed JSON object is rejected before any detector runs.
#[test]
fn engine_verify_rejects_a_malformed_opts_envelope() {
    let mut engine = open_real_fixture("minimal.pptx");
    for bad in [
        "",
        "not json at all",
        "null",
        r#""raster""#,
        r#"[{"raster":false}]"#,
        r#"{"raster":false"#,
        r#"{"raster":false} {"raster":true}"#,
    ] {
        let Err(err) = engine.verify(bad) else {
            panic!("{bad:?} is not an options object and must be rejected");
        };
        assert_eq!(err.code(), 1, "opts_json {bad:?}");
        assert_eq!(err.name(), "E_INVALID_ARG", "opts_json {bad:?}");
        assert_eq!(err.stage(), "verify", "opts_json {bad:?}");
    }
    // ...and the engine is still perfectly usable afterwards: a
    // rejected argument must not have poisoned or half-consumed
    // anything (nothing ran, so nothing could have).
    assert!(engine.verify("{}").is_ok());
}
