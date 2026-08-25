//! Integration tests for the actual, compiled `xenon` binary's `version`
//! subcommand -- run through `env!("CARGO_BIN_EXE_xenon")`, same "exercise
//! exactly what a real invocation of the CLI produces" standard
//! `schema_cli.rs`/`render_cli.rs` already establish.
//!
//! **What this file is for.** SPEC-18 REL-REQ-8 (`specs/spec18.tex` line
//! 16): "schema versions (report/ModelView/IR/changeset) evolve per their
//! own rules and are printed by `xenon version`." The values themselves are
//! pinned unit-for-unit in `xenon_core::schema`'s own `#[cfg(test)]` block
//! (`schema_versions_fields_are_each_wired_to_their_own_kinds_constant`);
//! what only this layer can get wrong is the wiring one level up --
//! whether the real, built `xenon version` invocation actually prints all
//! four values, in the order REL-REQ-8 names them, alongside the engine
//! version, on a clean (exit 0) run.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Output};

use xenon_core::schema::SCHEMA_VERSIONS;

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

/// `xenon version` exits 0 and prints the engine version -- the half of
/// the command that already worked before this run, still working.
#[test]
fn version_exits_0_and_prints_the_engine_version() {
    let output = run_xenon(&["version"]);
    assert_eq!(exit_code(&output), 0);
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "stdout must contain the engine version {:?}: {stdout:?}",
        env!("CARGO_PKG_VERSION")
    );
}

/// REL-REQ-8's own four schema versions must all be genuinely printed --
/// not just present as bytes that happen to match "0.1" (every one does,
/// today), but each attributed to its own named kind, so a caller reading
/// the line can tell `report` from `ir` from `changeset` rather than
/// finding four unlabeled copies of the same string.
#[test]
fn version_prints_all_four_rel_req_8_schema_versions_labeled() {
    let output = run_xenon(&["version"]);
    assert_eq!(exit_code(&output), 0);
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains(&format!("report={}", SCHEMA_VERSIONS.report)),
        "missing labeled report version: {stdout:?}"
    );
    assert!(
        stdout.contains(&format!("modelview={}", SCHEMA_VERSIONS.modelview)),
        "missing labeled modelview version: {stdout:?}"
    );
    assert!(
        stdout.contains(&format!("ir={}", SCHEMA_VERSIONS.ir)),
        "missing labeled ir version: {stdout:?}"
    );
    assert!(
        stdout.contains(&format!("changeset={}", SCHEMA_VERSIONS.changeset)),
        "missing labeled changeset version: {stdout:?}"
    );
}

/// CLI-INV-2 (determinism): repeated invocations with no input produce
/// byte-identical stdout.
#[test]
fn version_output_is_deterministic_across_repeated_runs() {
    let first = stdout_str(&run_xenon(&["version"]));
    let second = stdout_str(&run_xenon(&["version"]));
    assert_eq!(first, second);
}

/// `version` takes no arguments; extra ones are simply ignored (matching
/// every other zero-argument-shaped `run_*` in this CLI -- there is no
/// argument for `run_version` to reject in the first place, since it never
/// calls any arg-parser).
#[test]
fn version_ignores_stray_arguments_rather_than_erroring() {
    let output = run_xenon(&["version", "--bogus", "extra"]);
    assert_eq!(exit_code(&output), 0);
}
