//! Integration tests for the actual, compiled `xenon` binary's `open`
//! subcommand (SPEC-11's own command reference row) -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a real
//! invocation of the CLI produces" standard `render_cli.rs`'s own doc
//! comment already states, in a separate file so this run's edits stay
//! disjoint from that pre-existing file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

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
    let dir =
        std::env::temp_dir().join(format!("xenon-cli-open-test-{name}-{}", std::process::id()));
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

#[test]
fn open_reports_the_real_slide_and_part_counts_in_human_mode() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["open", fixture.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    // ORDER/STRUCTURE: the two counts must each appear as their own
    // correct number, not just "some digits somewhere" -- three-slides.pptx
    // has 3 slides and 15 real parts (independently reconfirmed this run
    // via a real ZIP-entry listing, see xenon-core::open's own test doc
    // comment).
    assert!(
        stdout.contains("3 slide"),
        "expected the 3-slide count in stdout, got: {stdout:?}"
    );
    assert!(
        stdout.contains("15 part"),
        "expected the 15-part count in stdout, got: {stdout:?}"
    );
    assert!(
        stdout.contains("Transitional"),
        "expected the Transitional variant in stdout, got: {stdout:?}"
    );
}

#[test]
fn open_json_emits_exactly_one_line_matching_the_slidespartsvariant_schema() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["open", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: --json stdout must carry exactly one document, got: {stdout:?}"
    );
    assert_eq!(
        lines[0], r#"{"slides":1,"parts":11,"variant":"Transitional"}"#,
        "minimal.pptx's own exact {{slides,parts,variant}} JSON shape"
    );
}

#[test]
fn open_json_output_is_byte_identical_across_repeated_runs_cli_inv_2() {
    // CLI-INV-2: same input + flags => byte-identical stdout in --json
    // mode.
    let fixture = corpus_fixture("three-slides.pptx");
    let first = run_xenon(&["open", "--json", fixture.to_str().expect("utf8 path")]);
    let second = run_xenon(&["open", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(
        first.stdout, second.stdout,
        "identical input + flags must produce byte-identical --json stdout"
    );
}

#[test]
fn open_nonexistent_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("open_nonexistent_file");
    let missing = dir.join("does-not-exist.pptx");
    let output = run_xenon(&["open", missing.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        4,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn open_corrupt_package_is_an_operation_error_exit_2_naming_an_e_star_code() {
    let dir = scratch_dir("open_corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");

    let output = run_xenon(&["open", bogus.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {stderr:?}"
    );
}

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document (`"the error-0.1 record on exit 2"`). Checked against the real
/// compiled binary's stdout, not just that the crate compiles: the record
/// must be exactly one line, must be the real API-REQ-27 shape (the same
/// six top-level keys `xenon_core::error::XnError::record`'s own test
/// pins), and must name the real catalog code this exact failure produces
/// -- while the previously-existing stderr line and exit code stay
/// byte-for-byte what `open_corrupt_package_is_an_operation_error_exit_2_
/// naming_an_e_star_code` (this file, no `--json`) already pins them to.
#[test]
fn open_json_corrupt_package_emits_an_error_0_1_record_on_stdout_exit_2() {
    let dir = scratch_dir("open_json_corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");

    let output = run_xenon(&["open", "--json", bogus.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // stderr is unchanged from the non-`--json` failure path: still the
    // human-readable `E_*`-leading line, nothing removed or reshaped.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must still name an E_* code on stderr, got: {stderr:?}"
    );

    // stdout now carries exactly one JSON document: the error-0.1 record,
    // not the old empty stdout the non-`--json` failure path still has.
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
        "must be the real error-0.1 envelope, in API-REQ-27's own field \
         order, got: {doc:?}"
    );
    assert!(
        doc.contains(r#""name":"E_NOT_OPC""#) || doc.contains(r#""name":"E_MALFORMED_REQUIRED""#),
        "the record's own name field must name the real catalog code this \
         failure produced, got: {doc:?}"
    );
    assert!(
        doc.contains(r#""stage":"open""#),
        "got: {doc:?}"
    );
    assert!(doc.ends_with(r#""details":{}}"#), "got: {doc:?}");
}

#[test]
fn open_missing_file_argument_is_a_usage_error_exit_3() {
    let output = run_xenon(&["open"]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn open_unrecognized_flag_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["open", fixture.to_str().expect("utf8 path"), "--bogus-flag"]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("--bogus-flag"));
}

#[test]
fn open_extra_positional_argument_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["open", fixture.to_str().expect("utf8 path"), "extra-arg"]);
    assert_eq!(exit_code(&output), 3);
}
