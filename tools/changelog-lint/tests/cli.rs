//! Integration tests for the actual, compiled `changelog-lint` binary
//! (SPEC-18 "Changelog fragment format") -- run through
//! `env!("CARGO_BIN_EXE_changelog-lint")`, not by calling
//! `xenon_changelog_lint::lint_fragment` directly, so these exercise real
//! process exit codes and real stdout/stderr text, the same standard
//! `crates/xenon-cli/tests/render_cli.rs` holds itself to for the `xenon`
//! binary.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(rel: &str) -> PathBuf {
    manifest_dir().join("tests").join("fixtures").join(rel)
}

fn run(args: &[&str], cwd: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_changelog-lint"));
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.output().expect("spawn changelog-lint binary")
}

#[test]
fn a_well_formed_fragment_file_exits_success() {
    let path = fixture("valid/added.md");
    let out = run(&[path.to_str().expect("utf8 path")], None);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("1 fragment(s) OK"),
        "expected an OK summary, got stdout={stdout:?}"
    );
}

#[test]
fn a_developer_voice_fragment_exits_failure_and_names_the_tell() {
    let path = fixture("invalid/refactor.md");
    let out = run(&[path.to_str().expect("utf8 path")], None);
    assert!(
        !out.status.success(),
        "a developer-voice fragment must not pass"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("FAIL"), "stderr={stderr:?}");
    assert!(
        stderr.contains("refactor"),
        "the specific tell should be named in the output, stderr={stderr:?}"
    );
}

/// One bad fragment among several arguments must fail the whole run --
/// a partial pass is not a pass (mirrors REL-REQ-7's "one red = no
/// release" posture at tool scale).
#[test]
fn one_bad_fragment_among_several_fails_the_whole_run() {
    let good = fixture("valid/added.md");
    let bad = fixture("invalid/refactor.md");
    let out = run(
        &[
            good.to_str().expect("utf8 path"),
            bad.to_str().expect("utf8 path"),
        ],
        None,
    );
    assert!(!out.status.success());
}

/// ORDER: with no file arguments, `changelog/*.md` is scanned in sorted
/// order, not filesystem/readdir order -- both fixture files are
/// deliberately malformed so both produce a FAIL line, and this asserts
/// the alphabetically-first file's FAIL line appears before the
/// alphabetically-last file's in the output (ARCH-REQ-18: no ambient-order
/// iteration reaching an output path).
#[test]
fn discovered_fragments_are_processed_in_sorted_filename_order() {
    let repo = fixture("repo_with_changelog");
    let out = run(&[], Some(&repo));
    assert!(
        !out.status.success(),
        "both fixture fragments are deliberately malformed"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr
        .find("a_should_come_first.md")
        .expect("first fixture file should be named in the output");
    let last = stderr
        .find("z_comes_last.md")
        .expect("second fixture file should be named in the output");
    assert!(
        first < last,
        "expected a_should_come_first.md before z_comes_last.md in output, got: {stderr}"
    );
}

/// STRUCTURE: a non-`.md` file sitting in `changelog/` must never be
/// picked up by the default scan -- presence in the directory is not the
/// same as being a fragment.
#[test]
fn non_markdown_files_in_changelog_dir_are_not_linted() {
    let repo = fixture("repo_with_changelog");
    let out = run(&[], Some(&repo));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("notes.txt"),
        "the non-.md fixture file must be ignored by discovery, stderr={stderr:?}"
    );
}

#[test]
fn no_changelog_dir_and_no_args_is_a_success_not_a_failure() {
    let repo = fixture("repo_without_changelog");
    let out = run(&[], Some(&repo));
    assert!(
        out.status.success(),
        "a repo with no changelog/ directory yet has nothing to lint, not a failure"
    );
}
