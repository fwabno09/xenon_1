//! SPEC-19 OBS-REQ-7/8 (debug bundles), exercised through the real,
//! compiled `xenon` binary -- same "actual CLI entry point" standard
//! `open_cli.rs`/`obs_logging.rs` already hold themselves to, via
//! `env!("CARGO_BIN_EXE_xenon")`.
//!
//! The headline proof: `xenon debug-bundle` then `xenon repro` on the
//! bundle it just wrote reports an identical outcome -- OBS-REQ-8's own
//! "create bundle -> reproduce -> identical outcome" acceptance test, run
//! end to end through the two real subcommands rather than only at the
//! `xenon_core::bundle` unit-test level.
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

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xenon-cli-debug-bundle-test-{name}-{}",
        std::process::id()
    ));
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
fn debug_bundle_then_repro_with_bundled_input_reports_identical() {
    let dir = scratch_dir("bundled_input");
    let fixture = corpus_fixture("ascii-text.pptx");
    let bundle = dir.join("bundle.zip");

    let build = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "--include-input",
        "-o",
        bundle.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&build),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let bundle_bytes = fs::read(&bundle).expect("read the bundle file");
    assert!(
        bundle_bytes.starts_with(b"PK"),
        "a debug bundle must be a real ZIP archive"
    );

    let repro = run_xenon(&["repro", bundle.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&repro),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&repro.stderr)
    );
    let stdout = String::from_utf8_lossy(&repro.stdout);
    assert!(stdout.contains("identical outcome"), "stdout: {stdout:?}");
}

#[test]
fn debug_bundle_without_include_input_then_repro_with_resupplied_input_reports_identical() {
    let dir = scratch_dir("resupplied_input");
    let fixture = corpus_fixture("three-slides.pptx");
    let bundle = dir.join("bundle.zip");

    let build = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
        "-o",
        bundle.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&build), 0);

    // Without --include-input, `repro` alone (no --input) must refuse:
    // the deck genuinely is not inside this bundle.
    let repro_missing = run_xenon(&["repro", bundle.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&repro_missing), 2);
    assert!(
        String::from_utf8_lossy(&repro_missing.stderr).contains("does not include the input"),
        "stderr: {}",
        String::from_utf8_lossy(&repro_missing.stderr)
    );

    // Re-supplying the *same* deck via --input succeeds.
    let repro_ok = run_xenon(&[
        "repro",
        bundle.to_str().expect("utf8 path"),
        "--input",
        fixture.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&repro_ok),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&repro_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&repro_ok.stdout).contains("identical outcome"));
}

#[test]
fn repro_with_the_wrong_resupplied_deck_is_rejected_not_silently_substituted() {
    let dir = scratch_dir("wrong_input");
    let fixture = corpus_fixture("ascii-text.pptx");
    let wrong_fixture = corpus_fixture("minimal.pptx");
    let bundle = dir.join("bundle.zip");

    let build = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "-o",
        bundle.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&build), 0);

    let repro = run_xenon(&[
        "repro",
        bundle.to_str().expect("utf8 path"),
        "--input",
        wrong_fixture.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&repro), 2);
    assert!(
        String::from_utf8_lossy(&repro.stderr).contains("does not match"),
        "stderr: {}",
        String::from_utf8_lossy(&repro.stderr)
    );
}

#[test]
fn debug_bundle_captures_a_failing_render_and_repro_still_reports_identical() {
    // DET-REQ-4: "failure bundles are this format" -- a bundle built for a
    // slide index that does not exist must still build (exit 0) and still
    // reproduce identically (the *recorded* outcome is itself the error).
    let dir = scratch_dir("failing_render");
    let fixture = corpus_fixture("ascii-text.pptx"); // exactly 1 slide
    let bundle = dir.join("bundle.zip");

    let build = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "99",
        "--include-input",
        "-o",
        bundle.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&build),
        0,
        "building a bundle for a captured failure must itself succeed; stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let repro = run_xenon(&["repro", bundle.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&repro),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&repro.stderr)
    );
    assert!(String::from_utf8_lossy(&repro.stdout).contains("identical outcome"));
}

#[test]
fn debug_bundle_include_input_makes_the_bundle_meaningfully_larger() {
    let dir = scratch_dir("size_comparison");
    let fixture = corpus_fixture("three-slides.pptx");
    let without_input = dir.join("without_input.zip");
    let with_input = dir.join("with_input.zip");

    let deck_len = fs::metadata(&fixture).expect("stat fixture").len();

    let build_without = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "-o",
        without_input.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&build_without), 0);
    let build_with = run_xenon(&[
        "debug-bundle",
        fixture.to_str().expect("utf8 path"),
        "--include-input",
        "-o",
        with_input.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&build_with), 0);

    let without_len = fs::metadata(&without_input).expect("stat bundle").len();
    let with_len = fs::metadata(&with_input).expect("stat bundle").len();
    assert!(
        with_len > without_len,
        "bundling the input deck ({deck_len} bytes) must make the archive \
         larger: without={without_len} with={with_len}"
    );
}

#[test]
fn debug_bundle_missing_file_argument_is_a_usage_error_exit_3() {
    let dir = scratch_dir("usage_missing_file");
    let bundle = dir.join("bundle.zip");
    let output = run_xenon(&["debug-bundle", "-o", bundle.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn debug_bundle_nonexistent_input_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("usage_missing_input_file");
    let missing = dir.join("does-not-exist.pptx");
    let bundle = dir.join("bundle.zip");
    let output = run_xenon(&[
        "debug-bundle",
        missing.to_str().expect("utf8 path"),
        "-o",
        bundle.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 4);
}

#[test]
fn repro_missing_bundle_argument_is_a_usage_error_exit_3() {
    let output = run_xenon(&["repro"]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn repro_on_a_bundle_zip_that_never_existed_is_an_io_error_exit_4() {
    let dir = scratch_dir("repro_missing_bundle");
    let missing = dir.join("does-not-exist.zip");
    let output = run_xenon(&["repro", missing.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 4);
}

#[test]
fn repro_on_a_file_that_is_not_a_zip_at_all_is_an_operation_error_exit_2() {
    let dir = scratch_dir("repro_not_a_zip");
    let bogus = dir.join("bogus.zip");
    fs::write(&bogus, b"not a zip file").expect("write bogus bundle");
    let output = run_xenon(&["repro", bogus.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 2);
}
