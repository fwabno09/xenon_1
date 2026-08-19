//! Integration tests for the actual, compiled `xenon` binary's
//! `serialize` subcommand (SPEC-11's own command-reference row: `--out
//! <file>` / `--check` "round-trip + loss report, write nothing";
//! "LossReport JSON in `--json`; exit 1 if unexplained > 0") -- run
//! through `env!("CARGO_BIN_EXE_xenon")`, same standard `render_cli.rs`'s
//! own doc comment states.
//!
//! **The property this file exists to defend.**
//! `xenon_core::engine::Engine::serialize` is a zero-edit *verbatim*
//! round trip whose loss summary is a fixed constant labelled
//! `"detector":"not-run"` -- no detector executes. A CLI that printed
//! that payload and exited 0 in silence would launder "we made no edits"
//! into "we verified no loss". So the tests below are not decoration:
//! they pin, against the real process's real stdout/stderr, that
//!
//! - the `"detector":"not-run"` field survives to stdout un-stripped
//!   (it is the machine-readable half of the caveat), and
//! - the written-out warning is present on **every** successful run,
//!   `--json` mode included, and actually says the report is not a
//!   verified-clean result.
//!
//! Both are exactly the kind of thing a well-meaning later edit
//! ("tidy up the output") silently removes, which is why they are
//! asserted rather than left to the doc comment.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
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

/// Same per-test scratch-directory recipe `render_cli.rs`'s own
/// `scratch_dir` already uses (no `tempfile` crate; see that function's
/// doc comment for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xenon-cli-ser-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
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

/// The library-side reference pair, through the same API-REQ-28 blob
/// envelope the CLI itself uses.
fn engine_serialize(fixture: &Path) -> (Vec<u8>, String) {
    let bytes = fs::read(fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine.serialize().expect("engine serialize succeeds")
}

/// The task's first half: the command must emit BOTH halves of
/// `Engine::serialize`'s `(bytes, loss_summary_json)` return -- the bytes
/// to `-o`, byte-for-byte what the engine produced, and the summary to
/// stdout.
#[test]
fn serialize_writes_the_engines_own_bytes_and_prints_its_own_loss_report() {
    let dir = scratch_dir("writes_bytes_and_report");
    let out = dir.join("roundtrip.pptx");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "serialize",
        fixture.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let (lib_bytes, lib_loss) = engine_serialize(&fixture);
    assert_eq!(
        fs::read(&out).expect("read CLI output"),
        lib_bytes,
        "-o must receive exactly Engine::serialize's own bytes"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&lib_loss),
        "human mode must print the engine's own loss summary; got stdout: {stdout:?}"
    );
}

/// CLI-REQ-3/8 machine mode: stdout carries **exactly one** JSON document
/// and nothing else, and that document is the engine's loss summary
/// verbatim -- `"detector":"not-run"` included. Stripping or "tidying"
/// that field would remove the only machine-readable signal that no
/// detection happened, so it is asserted by name.
#[test]
fn json_mode_stdout_is_the_engines_loss_report_verbatim_detector_field_included() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&[
        "serialize",
        fixture.to_str().expect("utf8 path"),
        "--check",
        "--json",
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let (_, lib_loss) = engine_serialize(&fixture);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout,
        format!("{lib_loss}\n"),
        "--json stdout must be the engine's loss summary and nothing else"
    );
    assert!(
        stdout.contains(r#""detector":"not-run""#),
        "the detector field is the machine-readable caveat and must never be \
         stripped; got: {stdout:?}"
    );
}

/// The task's second half, and the reason this command needed care at
/// all: the warning is unconditional. Asserted in BOTH modes, because
/// `--json` is exactly where a "stdout must stay clean" refactor would be
/// tempted to drop it (stderr is where CLI-REQ-8 puts human text, so it
/// costs the one-JSON-document rule nothing).
#[test]
fn every_successful_run_warns_that_the_loss_report_is_not_verified_clean() {
    let dir = scratch_dir("always_warns");
    let out = dir.join("roundtrip.pptx");
    let fixture = corpus_fixture("three-slides.pptx");
    let path = fixture.to_str().expect("utf8 path");
    let out_path = out.to_str().expect("utf8 path");

    let runs: [(&str, Vec<&str>); 3] = [
        ("human --check", vec!["serialize", path, "--check"]),
        ("json --check", vec!["serialize", path, "--check", "--json"]),
        ("human -o", vec!["serialize", path, "-o", out_path]),
    ];

    for (label, args) in runs {
        let output = run_xenon(&args);
        assert_eq!(exit_code(&output), 0, "{label} should succeed");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("NOT a verified-clean result"),
            "{label}: the caveat must be on stderr, got: {stderr:?}"
        );
        assert!(
            stderr.contains("No loss detector ran"),
            "{label}: the caveat must say plainly that nothing ran, got: {stderr:?}"
        );
        assert!(
            stderr.contains("cannot fire"),
            "{label}: the caveat must state that SPEC-11's exit-1 gate is \
             unreachable, got: {stderr:?}"
        );
    }
}

/// `--check` means "write nothing" (SPEC-11's own row), and the CLI must
/// still have done the real round trip to report on it.
#[test]
fn check_mode_writes_nothing_but_still_round_trips() {
    let dir = scratch_dir("check_writes_nothing");
    let fixture = corpus_fixture("three-slides.pptx");
    let before: Vec<_> = fs::read_dir(&dir).expect("read scratch").collect();
    assert!(before.is_empty(), "scratch dir starts empty");

    let output = run_xenon(&["serialize", fixture.to_str().expect("utf8 path"), "--check"]);
    assert_eq!(exit_code(&output), 0);

    let after: Vec<_> = fs::read_dir(&dir).expect("read scratch").collect();
    assert!(
        after.is_empty(),
        "--check must not create any file anywhere it was pointed"
    );

    let (lib_bytes, _) = engine_serialize(&fixture);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("{} bytes round-tripped", lib_bytes.len())),
        "--check must report the real round-tripped byte count ({}), got: {stdout:?}",
        lib_bytes.len()
    );
}

/// The one thing this command can honestly claim to have *checked*: that
/// the round trip reproduced the input byte for byte. It is a byte
/// comparison the CLI performs on data it already holds, and the output
/// says so in as many words -- so that a reader cannot mistake it for the
/// loss-detector result that did not happen.
#[test]
fn round_trip_byte_identity_is_reported_and_labelled_as_not_a_detector_result() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["serialize", fixture.to_str().expect("utf8 path"), "--check"]);
    assert_eq!(exit_code(&output), 0);

    let input_len = fs::read(&fixture).expect("read fixture").len();
    let (lib_bytes, _) = engine_serialize(&fixture);
    assert_eq!(
        lib_bytes.len(),
        input_len,
        "precondition: this corpus fixture round-trips byte-identically \
         (Engine::serialize's own doc comment); if that ever stops holding, \
         this test's expectation must be re-derived, not relaxed"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("round trip reproduced the input byte-for-byte"),
        "got stdout: {stdout:?}"
    );
    assert!(
        stdout.contains("not a loss-detector result"),
        "the byte comparison must be labelled as NOT a detector result, \
         got stdout: {stdout:?}"
    );
}

/// v1.9 exit-code matrix, slot 3: `--check` writes nothing, so combining
/// it with `-o` is a contradiction the parser refuses rather than
/// silently resolving one way.
#[test]
fn check_with_out_is_a_usage_error() {
    let dir = scratch_dir("check_with_out_is_usage");
    let out = dir.join("never.pptx");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "serialize",
        fixture.to_str().expect("utf8 path"),
        "--check",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(!out.exists());
}

/// Neither `-o` nor `--check` leaves the command with nothing to do with
/// the bytes it produced -- also slot 3.
#[test]
fn neither_out_nor_check_is_a_usage_error() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["serialize", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 3);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--check"),
        "the usage error should name the alternative, got: {stderr:?}"
    );
}

/// v1.9 exit-code matrix, slot 2: the engine looked at real input and
/// said no, naming its `E_*` code on stderr (CLI-REQ-2).
#[test]
fn a_non_opc_input_is_an_engine_error_naming_its_catalog_code() {
    let fixture = repo_root().join("Cargo.toml");
    let output = run_xenon(&["serialize", fixture.to_str().expect("utf8 path"), "--check"]);
    assert_eq!(exit_code(&output), 2);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC"),
        "CLI-REQ-2: exit-2 failures name the E_* code, got: {stderr:?}"
    );
    assert!(
        !stderr.contains("NOT a verified-clean result"),
        "the caveat belongs to SUCCESSFUL runs only -- a failed open printed \
         no report to qualify; got: {stderr:?}"
    );
}

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document -- the identical gap `open_cli.rs`/`inspect_cli.rs`/
/// `verify_cli.rs` each pin closed, checked here for `serialize`'s own
/// `open_engine_for` failure branch. `a_non_opc_input_is_an_engine_error_
/// naming_its_catalog_code` above (no `--json`) already pins the
/// unchanged stderr line and exit code.
#[test]
fn json_mode_non_opc_input_emits_an_error_0_1_record_on_stdout_exit_2() {
    let fixture = repo_root().join("Cargo.toml");
    let output = run_xenon(&[
        "serialize",
        fixture.to_str().expect("utf8 path"),
        "--check",
        "--json",
    ]);
    assert_eq!(exit_code(&output), 2);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC"),
        "CLI-REQ-2: exit-2 failures must still name the E_* code on stderr, got: {stderr:?}"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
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
    assert!(doc.contains(r#""name":"E_NOT_OPC""#), "got: {doc:?}");
    // Stage is `"open"`, not `"serialize"`: this failure is
    // `open_engine_for`'s shared `Engine::open` call, whose own
    // `map_package_error("open", ...)` call site names the stage --
    // `crates/xenon-core/src/engine.rs`'s own `Engine::open`.
    assert!(doc.contains(r#""stage":"open""#), "got: {doc:?}");
    assert!(doc.ends_with(r#""details":{}}"#), "got: {doc:?}");
}

/// v1.9 exit-code matrix, slot 4: the input could not be read at all, so
/// the engine never saw it.
#[test]
fn missing_input_file_is_an_io_error() {
    let dir = scratch_dir("missing_input_is_io");
    let missing = dir.join("no-such-deck.pptx");
    let output = run_xenon(&["serialize", missing.to_str().expect("utf8 path"), "--check"]);
    assert_eq!(exit_code(&output), 4);
}
