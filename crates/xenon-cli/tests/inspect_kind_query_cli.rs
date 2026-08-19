//! Integration tests for `xenon inspect`'s `--kind K` / `--query JSON`
//! flags (SPEC-11 v1.9 EXPANSION's own `xenon inspect FILE [--query JSON |
//! --kind K ...] [--paginate]` grammar line, wired to
//! `xenon_core::engine::Engine::model_view` this run -- see
//! `crates/xenon-cli/src/main.rs`'s own top-of-file doc comment, the entry
//! closing the original gap note, for the full reasoning). Kept in its own
//! file, same reason `render_thumb_edge_cli.rs`'s own doc comment gives
//! for splitting from `render_cli.rs`: this run's edits stay disjoint from
//! the pre-existing `inspect_cli.rs`, which is left completely untouched
//! and still exercises (and pins) the no-flag fixed-view behavior this
//! file's own flags must not disturb.
//!
//! Run through `env!("CARGO_BIN_EXE_xenon")`, the same real-binary,
//! real-exit-code standard every other file in this directory holds
//! itself to. Where a test needs a ground truth to compare the CLI's own
//! output against, it calls `xenon_core::engine::Engine::model_view`
//! directly -- the exact same pattern `timeline_cli.rs`'s own
//! `engine_timeline` helper already established for `Engine::
//! compile_timeline`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use xenon_core::engine::{Blob, Engine};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_fixture(name: &str) -> PathBuf {
    let path = repo_root().join("corpus").join("00_smoke").join(name);
    assert!(
        path.exists(),
        "corpus fixture {name} must exist at {}",
        path.display()
    );
    path
}

fn run_xenon(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xenon"))
        .args(args)
        .output()
        .expect("spawn the built xenon binary")
}

fn exit_code(output: &Output) -> i32 {
    output.status.code().expect("process exited with a code")
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is valid UTF-8")
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is valid UTF-8")
}

/// The library-side reference: the exact bytes `Engine::model_view`
/// produces for a given `query_json`, opened through the same API-REQ-28
/// blob envelope the CLI itself uses (identical recipe to
/// `timeline_cli.rs`'s own `engine_timeline` helper, one level more
/// general since `model_view` takes a whole query object rather than one
/// integer).
fn engine_model_view(fixture: &std::path::Path, query_json: &str) -> String {
    let bytes = fs::read(fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine
        .model_view(query_json)
        .expect("engine model_view succeeds for this query")
}

// --------------------------------------------------------- --kind K

/// The property this file most exists to check: `--kind meta` is a real,
/// thin passthrough -- its stdout is not merely "some JSON", it is
/// `Engine::model_view(r#"{"kind":"meta"}"#)`'s own bytes, byte-for-byte.
#[test]
fn inspect_kind_meta_matches_engine_model_view_json_exactly() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = engine_model_view(&fixture, r#"{"kind":"meta"}"#);
    assert_eq!(
        stdout_str(&output).trim_end(),
        expected,
        "CLI --kind meta must match Engine::model_view's own JSON exactly"
    );
    // Sanity that this is really the meta payload, not an accidental
    // match on an empty/placeholder string.
    assert!(expected.contains(r#""kind":"meta""#));
    assert!(expected.contains(r#""slide_count":3"#));
}

/// Same property, `"document"` kind -- a second real kind, and a
/// list-shaped response (part inventory) unlike `"meta"`'s flat fields.
#[test]
fn inspect_kind_document_matches_engine_model_view_json_exactly() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = engine_model_view(&fixture, r#"{"kind":"document"}"#);
    assert_eq!(stdout_str(&output).trim_end(), expected);
    assert!(expected.contains(r#""kind":"document""#));
}

/// Same property, `"diagnostics"` kind with no filters -- the documented
/// "empty before any verify call, not an error" case (this run's own
/// `Engine::model_view_diagnostics`), checked through the real CLI rather
/// than assumed.
#[test]
fn inspect_kind_diagnostics_matches_engine_model_view_json_exactly() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "diagnostics",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = engine_model_view(&fixture, r#"{"kind":"diagnostics"}"#);
    assert_eq!(stdout_str(&output).trim_end(), expected);
    assert!(expected.contains(r#""kind":"diagnostics""#));
    assert!(
        expected.contains(r#""total":0"#),
        "no verify was ever run in this fresh Engine, so the diagnostics \
         list must be empty, not an error: {expected}"
    );
}

/// `--kind K` output is one JSON document on stdout and nothing else --
/// CLI-REQ-8's own single-document rule, checked the same way
/// `inspect_cli.rs`'s own `--json` test already checks it for the
/// fixed-view path.
#[test]
fn inspect_kind_output_is_exactly_one_line_on_stdout() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: exactly one JSON document, got: {stdout:?}"
    );
}

/// `--kind` output does not change shape under `--json` -- same
/// "no separate human form to switch away from" posture
/// `run_timeline`'s/`run_schema`'s own doc comments already establish and
/// `timeline_cli.rs` already pins for `timeline`; checked here for
/// `inspect --kind` specifically since it is a new instance of that same
/// posture, not inherited test coverage.
#[test]
fn inspect_kind_json_flag_is_a_no_op_on_stdout() {
    let fixture = corpus_fixture("three-slides.pptx");
    let without_json = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
    ]);
    let with_json = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
        "--json",
    ]);
    assert_eq!(exit_code(&without_json), 0);
    assert_eq!(exit_code(&with_json), 0);
    assert_eq!(
        stdout_str(&without_json),
        stdout_str(&with_json),
        "--json must not change --kind's stdout shape (no alternate human \
         form exists for this passthrough)"
    );
}

/// CLI-INV-2: same input + flags => byte-identical stdout, checked for
/// the new `--kind` path specifically (`inspect_cli.rs`'s own identically
/// named test already covers this for the no-flag `--json` path).
#[test]
fn inspect_kind_output_is_byte_identical_across_repeated_runs_cli_inv_2() {
    let fixture = corpus_fixture("three-slides.pptx");
    let first = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
    ]);
    let second = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
    ]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(first.stdout, second.stdout);
}

// --------------------------------------------------------- --query JSON

/// `--query JSON` reaches the identical engine call `--kind meta` does
/// when the caller spells out the same one-field envelope by hand -- the
/// pass-through property stated for the *other* half of SPEC-11's
/// alternative, checked against the same library-side reference.
#[test]
fn inspect_query_json_matches_engine_model_view_json_exactly() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--query",
        r#"{"kind":"meta"}"#,
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = engine_model_view(&fixture, r#"{"kind":"meta"}"#);
    assert_eq!(stdout_str(&output).trim_end(), expected);
}

/// `--query` is the real escape hatch `--kind` alone cannot reach: a
/// `"diagnostics"` filter field (`min_severity`) that `--kind diagnostics`
/// alone has no flag for. Proves this file's own claim (main.rs's doc
/// comment) that `--query` -- not a per-kind flag this CLI does not add --
/// is how a caller reaches kind-specific parameters.
#[test]
fn inspect_query_json_carries_a_real_diagnostics_filter_field() {
    let fixture = corpus_fixture("minimal.pptx");
    let query = r#"{"kind":"diagnostics","min_severity":"error"}"#;
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--query",
        query,
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = engine_model_view(&fixture, query);
    assert_eq!(stdout_str(&output).trim_end(), expected);
}

/// And the same property `--kind`'s own output-is-and-stays-JSON tests
/// establish, checked for `--query` too: exactly one document, byte-
/// identical across repeats.
#[test]
fn inspect_query_output_is_one_line_and_repeat_stable() {
    let fixture = corpus_fixture("three-slides.pptx");
    let args = [
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--query",
        r#"{"kind":"document"}"#,
    ];
    let first = run_xenon(&args);
    let second = run_xenon(&args);
    assert_eq!(exit_code(&first), 0, "stderr: {}", stderr_str(&first));
    assert_eq!(
        stdout_str(&first).lines().count(),
        1,
        "CLI-REQ-8: exactly one JSON document, got: {:?}",
        stdout_str(&first)
    );
    assert_eq!(first.stdout, second.stdout);
}

// ------------------------------------------------ mutual exclusivity

/// SPEC-11's own grammar line spells `--query JSON | --kind K` as an
/// alternative, not a combinable pair -- `parse_inspect_args` rejects
/// both together as a usage error before either ever reaches the engine.
#[test]
fn inspect_kind_and_query_together_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
        "--query",
        r#"{"kind":"meta"}"#,
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("--kind") && stderr.contains("--query"),
        "usage error must name both mutually-exclusive flags, got: {stderr:?}"
    );
}

#[test]
fn inspect_kind_without_a_value_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["inspect", fixture.to_str().expect("utf8 path"), "--kind"]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
}

#[test]
fn inspect_query_without_a_value_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["inspect", fixture.to_str().expect("utf8 path"), "--query"]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
}

// ------------------------------------------------ honest engine errors

/// An unrecognized `--kind` value is not a CLI-side usage error (this
/// file's own doc comment / main.rs's doc comment: this file does not
/// duplicate the six-kind list) -- it reaches the real engine, which
/// answers `E_QUERY` with the supported list, exit 2, exactly like every
/// other "the engine said no about real input" case in this CLI.
#[test]
fn inspect_kind_unknown_value_is_an_operation_error_exit_2_naming_e_query() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "not-a-real-kind",
    ]);
    assert_eq!(exit_code(&output), 2, "stderr: {}", stderr_str(&output));
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("E_QUERY"),
        "CLI-REQ-2: exit-2 failures must name an E_* code, got: {stderr:?}"
    );
}

/// `--kind slide` alone (no `--index`, deliberately not a flag this CLI
/// adds -- main.rs's own doc comment) is exactly the same E_QUERY the
/// engine gives for a hand-written `{"kind":"slide"}` with no `index`
/// field: proof this really is a thin, unopinionated passthrough rather
/// than a CLI that quietly invents a default index.
#[test]
fn inspect_kind_slide_without_index_matches_the_engines_own_e_query_rejection() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "slide",
    ]);
    assert_eq!(exit_code(&output), 2, "stderr: {}", stderr_str(&output));
    assert!(stderr_str(&output).contains("E_QUERY"));

    // The library-side reference: `Engine::model_view` on the identical
    // one-field envelope, called directly. Its Display text must name the
    // same catalog code the CLI's own stderr line does.
    let bytes = fs::read(&fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    let err = engine
        .model_view(r#"{"kind":"slide"}"#)
        .expect_err("index-less slide query must fail");
    assert!(format!("{err}").contains("E_QUERY"));
}

// ------------------------------------------------------- --paginate

/// `--paginate` is deliberately not implemented this run (main.rs's own
/// doc comment: the spec names an NDJSON framing but not a per-kind page
/// shape) -- it is an ordinary unrecognized flag, exit 3, the same as any
/// other flag this command has never heard of. Pinned so a future run
/// that *does* implement it changes this test on purpose, not by
/// accident.
#[test]
fn inspect_paginate_is_still_an_unrecognized_flag_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    assert!(stderr_str(&output).contains("--paginate"));
}

// ------------------------------------- no-flag path: real regression check

/// **The regression check this file exists to also carry, not just new-
/// feature coverage**: `xenon inspect FILE` and `xenon inspect FILE
/// --json`, with NEITHER `--kind` nor `--query`, must still print exactly
/// the fixed slide/master/notes-master view this command has always
/// printed -- byte-for-byte the same text captured from the real built
/// binary of the unmodified `git show
/// loop/round10-merged-r10:crates/xenon-cli/src/main.rs` revision (this
/// branch's own merge-base, before this run's `--kind`/`--query` edit),
/// run against this exact fixture. A bug that made the new
/// `--kind`/`--query` branch fire even when neither flag was given --
/// e.g. an `Option` defaulting to `Some("")` instead of `None` -- would
/// change this output (wrong shape entirely, a `model_view` document
/// instead of the fixed view) and fail this test, even though every
/// `--kind`/`--query`-specific test above would still pass.
#[test]
fn inspect_no_flag_human_output_is_byte_identical_to_the_pre_change_golden() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["inspect", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = format!(
        "inspected {}: 3 slide(s), 1 master(s), notes-master: no\n\
         \x20 slide 1: id=c95465136006e7aecbc3ac1081ded0bd part=/ppt/slides/slide1.xml layout=/ppt/slideLayouts/slideLayout1.xml\n\
         \x20 slide 2: id=ed46e68458c3694013da3b7769374da7 part=/ppt/slides/slide2.xml layout=/ppt/slideLayouts/slideLayout1.xml\n\
         \x20 slide 3: id=1b717a9fe24ce4b28ece58a4f4f6a81e part=/ppt/slides/slide3.xml layout=/ppt/slideLayouts/slideLayout1.xml\n\
         \x20 master 1: id=74efaf07fb476907cbd035dcf80d635d part=/ppt/slideMasters/slideMaster1.xml\n",
        fixture.to_str().expect("utf8 path"),
    );
    assert_eq!(
        stdout_str(&output),
        expected,
        "no-flag human output regressed from its pre-existing shape"
    );
}

#[test]
fn inspect_no_flag_json_output_is_byte_identical_to_the_pre_change_golden() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = "{\"slides\":[\
        {\"index\":1,\"id\":\"c95465136006e7aecbc3ac1081ded0bd\",\"part_name\":\"/ppt/slides/slide1.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"},\
        {\"index\":2,\"id\":\"ed46e68458c3694013da3b7769374da7\",\"part_name\":\"/ppt/slides/slide2.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"},\
        {\"index\":3,\"id\":\"1b717a9fe24ce4b28ece58a4f4f6a81e\",\"part_name\":\"/ppt/slides/slide3.xml\",\"layout_part_name\":\"/ppt/slideLayouts/slideLayout1.xml\"}\
        ],\"masters\":[\
        {\"index\":1,\"id\":\"74efaf07fb476907cbd035dcf80d635d\",\"part_name\":\"/ppt/slideMasters/slideMaster1.xml\"}\
        ],\"notes_master\":null}\n";
    assert_eq!(
        stdout_str(&output),
        expected,
        "no-flag --json output regressed from its pre-existing shape"
    );
}
