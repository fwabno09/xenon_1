//! Integration tests for the actual, compiled `xenon` binary's `timeline`
//! subcommand (SPEC-11's own command-reference row, `xenon timeline
//! <file>` / `--slide <n>` / "IR JSON") -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a real
//! invocation of the CLI produces" standard `render_cli.rs`/
//! `thumbnails_cli.rs`'s own doc comments already state.
//!
//! **What this file is actually for.** `xenon timeline` is a pass-through
//! over `xenon_core::engine::Engine::compile_timeline`, which owns the
//! whole IR compile and is already pinned byte-exact against the real
//! `anim-timing.pptx` fixture by
//! `crates/xenon-core/tests/compile_timeline_e2e.rs`. So the properties
//! worth checking at this layer are the ones only the CLI wrapper can get
//! wrong:
//!
//! 1. that SPEC-11's 1-based `--slide N` maps to API-REQ-4/5's 0-based
//!    engine index, checked against real `Engine::compile_timeline` bytes
//!    rather than asserted in a comment (the same standard
//!    `thumbnails_cli.rs`'s own doc comment sets for its own `--slide`);
//! 2. that an ABSENT `--slide` defaults to the first slide;
//! 3. that `--json` really is a no-op on stdout, as
//!    `crates/xenon-cli/src/main.rs`'s own `run_timeline` doc comment
//!    claims;
//! 4. that the partial-IR honesty caveat this run's own brief requires
//!    actually reaches stderr on every successful run;
//! 5. the v1.9 exit-code matrix rows this command can reach (2 `E_RANGE`,
//!    3 usage, 4 I/O).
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

/// The library-side reference: the exact bytes `Engine::compile_timeline`
/// produces for a 0-BASED index, opened through the same API-REQ-28 blob
/// envelope the CLI itself uses.
fn engine_timeline(fixture: &std::path::Path, slide_0based: u32) -> String {
    let bytes = fs::read(fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine
        .compile_timeline(slide_0based)
        .expect("engine compile_timeline succeeds")
}

/// The property this whole file exists to check: `--slide 2` (SPEC-11's
/// 1-based surface) reaches the same document as
/// `Engine::compile_timeline(1)` (API-REQ-4/5's 0-based surface) for the
/// SAME real, animated slide -- not merely "some JSON came out". Checked
/// against the fixture's own reversed `p:sldIdLst` (documented in
/// `compile_timeline_e2e.rs`), which makes a lexicographic or off-by-one
/// index bug address the wrong (empty) slide instead.
#[test]
fn timeline_slide_2_selects_the_real_animated_slide_matching_the_engine() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));

    let expected = engine_timeline(&fixture, 1);
    assert_eq!(stdout_str(&output).trim_end(), expected);
    assert!(
        stdout_str(&output).contains(r#""source":{"part":"/ppt/slides/slide1.xml"}"#),
        "stdout must really carry the animated slide's own opaque-node source part: {}",
        stdout_str(&output)
    );
}

/// An ABSENT `--slide` must default to the first slide (engine index 0),
/// not error and not silently pick something else -- this fixture's
/// presentation-order slide 0 has no `p:timing` at all, so its IR is the
/// distinctive `"nodes":[]` empty document.
#[test]
fn timeline_with_no_slide_flag_defaults_to_the_first_slide() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&["timeline", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));

    let expected = engine_timeline(&fixture, 0);
    assert_eq!(stdout_str(&output).trim_end(), expected);
    assert!(stdout_str(&output).contains(r#""nodes":[]"#));
}

/// `run_timeline`'s own doc comment claims `--json` is accepted but
/// changes nothing -- checked here as real byte equality between the two
/// invocations, not merely "both exit 0".
#[test]
fn timeline_json_flag_does_not_change_stdout() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let without_json = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
    ]);
    let with_json = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
        "--json",
    ]);
    assert_eq!(exit_code(&without_json), 0);
    assert_eq!(exit_code(&with_json), 0);
    assert_eq!(stdout_str(&without_json), stdout_str(&with_json));
}

/// This run's own honesty requirement: the partial-IR caveat must reach
/// stderr on every successful compile, naming at least one of the fields
/// `xenon_core::timeline`'s own module doc comment says this build cannot
/// emit -- a reader must not be able to miss it.
#[test]
fn timeline_prints_the_partial_ir_caveat_to_stderr_on_success() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
    ]);
    assert_eq!(exit_code(&output), 0);
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("PARTIAL") && stderr.contains("transition"),
        "stderr must carry the partial-IR honesty caveat, got: {stderr:?}"
    );
    // stdout must stay exactly one JSON document (CLI-REQ-8): the caveat
    // must never leak onto stdout even without --json.
    assert!(!stdout_str(&output).contains("PARTIAL"));
}

/// SPEC-11's `--slide` is 1-based; `--slide 0` names no slide and must be
/// refused as usage (exit 3), the same posture `thumbnails --slide 0`
/// already takes.
#[test]
fn timeline_rejects_slide_zero_as_a_usage_error() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "0",
    ]);
    assert_eq!(exit_code(&output), 3);
}

/// App D's E_RANGE column for `compile_timeline`: a `--slide` past the end
/// of a real deck is an exit-2 engine refusal, not a crash or a silent
/// empty document. `anim-timing.pptx` is a real two-slide deck (pinned by
/// `compile_timeline_e2e.rs`'s own `slide_count() == 2` assertion), so
/// `--slide 3` (1-based) is the first out-of-range value.
#[test]
fn timeline_out_of_range_slide_exits_2_and_names_e_range() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "3",
    ]);
    assert_eq!(exit_code(&output), 2);
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("E_RANGE"),
        "stderr must name the catalog code: {stderr:?}"
    );
}

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document -- the identical gap `open_cli.rs`/`inspect_cli.rs`/
/// `verify_cli.rs`/`serialize_cli.rs`/`edit_cli.rs` each pin closed, checked
/// here for `timeline`. This is the one command whose own doc comment
/// (`run_timeline`, `crates/xenon-cli/src/main.rs`) says `--json` is a
/// no-op for a SUCCESSFUL compile -- `timeline_json_flag_does_not_change_
/// stdout` above pins that half unchanged -- but the FAILURE path is a
/// separate half of the same SPEC-11 contract and is wired here exactly
/// like every other command's. `timeline_out_of_range_slide_exits_2_and_
/// names_e_range` above (no `--json`) already pins the unchanged stderr
/// line and exit code for the identical failure.
#[test]
fn timeline_json_out_of_range_slide_emits_an_error_0_1_record_on_stdout_exit_2() {
    let fixture = corpus_fixture("anim-timing.pptx");
    let output = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "3",
        "--json",
    ]);
    assert_eq!(exit_code(&output), 2);
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("E_RANGE"),
        "CLI-REQ-2: exit-2 failures must still name the catalog code on \
         stderr, got: {stderr:?}"
    );

    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: --json stdout must carry exactly one document even on \
         failure, got: {stdout:?}"
    );
    let doc = lines[0];
    assert!(
        doc.starts_with(r#"{"error_version":"0.1","code":"#),
        "must be the real error-0.1 envelope, got: {doc:?}"
    );
    assert!(doc.contains(r#""name":"E_RANGE""#), "got: {doc:?}");
    // Unlike the other error-0.1 tests in this branch, `details` here is
    // NOT the empty-object default: `Engine::compile_timeline`'s own
    // `E_RANGE` construction is `XnError::with_details(..., "slide_count")`
    // (`crates/xenon-core/src/engine.rs`), so the real record carries the
    // deck's actual slide count rather than `{}`.
    assert!(
        doc.contains(r#""details":{"slide_count":2}"#),
        "anim-timing.pptx is a real two-slide deck (compile_timeline_e2e.rs's \
         own slide_count() == 2 assertion); got: {doc:?}"
    );
}

/// The identical error-0.1-on-stdout gap for `timeline`'s FIRST failure
/// branch, `open_engine_for`'s own `Package::open` refusal, distinct from
/// the `compile_timeline`-stage `E_RANGE` case above.
#[test]
fn timeline_json_non_opc_input_emits_an_error_0_1_record_on_stdout_exit_2() {
    let bogus = repo_root().join("Cargo.toml");
    let output = run_xenon(&["timeline", bogus.to_str().expect("utf8 path"), "--json"]);
    assert_eq!(exit_code(&output), 2);
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("E_NOT_OPC"),
        "got: {stderr:?}"
    );

    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "got: {stdout:?}");
    let doc = lines[0];
    assert!(
        doc.starts_with(r#"{"error_version":"0.1","code":"#),
        "got: {doc:?}"
    );
    assert!(doc.contains(r#""name":"E_NOT_OPC""#), "got: {doc:?}");
    assert!(doc.contains(r#""stage":"open""#), "got: {doc:?}");
}

/// A file that does not exist at all is an invocation/IO problem the
/// engine never got to look at -- exit 4, the same v1.9-exit-code-matrix
/// precedent every other command in this file already follows.
#[test]
fn timeline_missing_file_exits_4() {
    let output = run_xenon(&["timeline", "/no/such/file/exists.pptx"]);
    assert_eq!(exit_code(&output), 4);
}
