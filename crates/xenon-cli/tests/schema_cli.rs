//! Integration tests for the actual, compiled `xenon` binary's `schema`
//! subcommand (SPEC-11's own command-reference row, `xenon schema` /
//! `--kind report|modelview|ir|changeset`) -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a real
//! invocation of the CLI produces" standard `render_cli.rs`/
//! `thumbnails_cli.rs`'s own doc comments already state.
//!
//! **What this file is actually for.** The publication decision itself
//! (which kinds are real, which reasons they carry) is
//! `xenon_core::schema`'s own job, already pinned unit-for-unit in that
//! module's own `#[cfg(test)]` block. What only THIS layer can get wrong
//! is the wiring: that `--kind` really reaches `schema_document`, that the
//! CLI maps `Published`/`Unpublished`/`UnknownKind` to the right exit
//! codes, that a missing `--kind` is a usage error rather than a panic or
//! a silent default, and that `--json` really is documented-as a no-op.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Output};

use xenon_core::schema::{schema_document, SCHEMA_KINDS};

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

/// The one published kind: stdout must be exactly the library's own
/// derived document, byte for byte, not a CLI-side reformatting of it
/// (CLI-REQ-3's "engine JSON verbatim on stdout").
#[test]
fn schema_kind_error_prints_the_derived_document_verbatim() {
    let output = run_xenon(&["schema", "--kind", "error"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let expected = schema_document("error").expect("error kind is published");
    assert_eq!(stdout_str(&output).trim_end(), expected);
    // A sanity floor on the document's own content, independent of the
    // library's internal wiring: it must look like a real JSON Schema
    // document, not an empty or placeholder string.
    assert!(stdout_str(&output).contains("\"$schema\""));
    assert!(stdout_str(&output).contains("\"error-0.1.schema.json\""));
}

/// Every OTHER kind SPEC-11/CLI-REQ-10 name is unpublished today: exit 2
/// (operation failed -- this build has nothing to give), never a
/// fabricated document on stdout, and the kind's own name appears on
/// stderr so a caller can tell which one it asked for.
#[test]
fn schema_every_unpublished_kind_exits_2_and_prints_nothing_on_stdout() {
    for entry in SCHEMA_KINDS {
        if entry.kind == "error" {
            continue;
        }
        let output = run_xenon(&["schema", "--kind", entry.kind]);
        assert_eq!(
            exit_code(&output),
            2,
            "kind {:?} should exit 2, stderr: {}",
            entry.kind,
            stderr_str(&output)
        );
        assert!(
            stdout_str(&output).is_empty(),
            "kind {:?} must print nothing on stdout when unpublished, got: {:?}",
            entry.kind,
            stdout_str(&output)
        );
        assert!(
            stderr_str(&output).contains(entry.kind),
            "stderr must name the kind {:?} that was refused: {}",
            entry.kind,
            stderr_str(&output)
        );
    }
}

/// A `--kind` token naming no row at all is a usage error (exit 3),
/// distinct from a real-but-unpublished kind (exit 2) -- the caller
/// mistyped or invented a kind, which this CLI's own usage-error slot
/// exists for.
#[test]
fn schema_unknown_kind_exits_3_and_lists_the_known_kinds() {
    let output = run_xenon(&["schema", "--kind", "bogus-kind-nobody-asked-for"]);
    assert_eq!(exit_code(&output), 3);
    let stderr = stderr_str(&output);
    assert!(stderr.contains("bogus-kind-nobody-asked-for"));
    assert!(
        stderr.contains("error"),
        "known-kinds list must include error: {stderr}"
    );
    assert!(
        stderr.contains("report"),
        "known-kinds list must include report: {stderr}"
    );
}

/// SPEC-11's own row requires `--kind`; omitting it entirely is a usage
/// error (exit 3), not a silent default to any one kind and not a crash.
#[test]
fn schema_missing_kind_flag_exits_3() {
    let output = run_xenon(&["schema"]);
    assert_eq!(exit_code(&output), 3);
}

/// `run_schema`'s own doc comment claims `--json` is accepted but changes
/// nothing -- checked as real byte equality, not merely "both exit 0".
#[test]
fn schema_json_flag_does_not_change_stdout() {
    let without_json = run_xenon(&["schema", "--kind", "error"]);
    let with_json = run_xenon(&["schema", "--kind", "error", "--json"]);
    assert_eq!(exit_code(&without_json), 0);
    assert_eq!(exit_code(&with_json), 0);
    assert_eq!(stdout_str(&without_json), stdout_str(&with_json));
}
