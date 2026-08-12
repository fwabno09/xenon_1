//! Integration tests for the actual, compiled `xenon` binary's `schema`
//! subcommand (SPEC-11's own command-reference row `xenon schema` /
//! `--kind report|modelview|ir|changeset` / "the JSON Schema document",
//! and CLI-REQ-10's "`xenon schema` can print each") -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same standard as the other `*_cli.rs`
//! files here.
//!
//! **What these tests are actually pinning.** This workspace publishes no
//! `.schema.json` file at all (see `crates/xenon-core/src/schema.rs`'s own
//! module doc comment for the search), so the interesting behavior is not
//! "a document comes out" -- it is that the command *distinguishes* three
//! outcomes and reports the unpublished ones with a reason instead of a
//! fabricated document: a spec-named-but-unpublished kind (exit 2 + its
//! own reason), an invented kind (exit 3 + the known list), and the one
//! generated kind (exit 0 + a document, plus a stderr caveat about what
//! "published" means here).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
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

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

/// The seven kinds SPEC-11's `--kind` row and CLI-REQ-10's own list name
/// that this build cannot publish.
const UNPUBLISHED_KINDS: &[&str] = &[
    "report",
    "modelview",
    "ir",
    "changeset",
    "lossreport",
    "frames-metadata",
    "version",
];

/// The premise the whole command rests on, re-checked here rather than
/// taken on trust from a doc comment: there really is no `.schema.json`
/// file in this repository. If one ever lands, this test fails and
/// `SCHEMA_KINDS`' "unpublished" reasons must be revisited -- which is
/// exactly the intended signal.
#[test]
fn the_repository_still_contains_no_schema_json_file() {
    let mut found: Vec<String> = Vec::new();
    // Walk the tracked source/spec/doc trees. `target/` and `.git/` are
    // deliberately not walked (build output and object storage are not
    // repository artifacts), matching the search the schema module's own
    // doc comment describes.
    for top in ["crates", "specs", "appendix", "docs", "tools", "corpus"] {
        let dir = repo_root().join(top);
        if dir.exists() {
            walk(&dir, &mut found);
        }
    }
    assert!(
        found.is_empty(),
        "a .schema.json file now exists ({found:?}); crates/xenon-core/src/schema.rs's \
         unpublished reasons are stale and must be revisited"
    );
}

fn walk(dir: &PathBuf, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, found);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".schema.json"))
        {
            found.push(path.display().to_string());
        }
    }
}

#[test]
fn schema_with_no_kind_prints_the_publication_table_for_every_spec_named_kind() {
    let output = run_xenon(&["schema"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_of(&output));
    let stdout = stdout_of(&output);

    for kind in UNPUBLISHED_KINDS {
        assert!(
            stdout.contains(kind),
            "the table must list the spec-named kind {kind:?}: {stdout}"
        );
    }
    assert!(stdout.contains("error"), "{stdout}");
    // Not merely present -- each unpublished row must carry its own
    // `why:` line. A table that listed the kinds without reasons would
    // be no better than the "Absent" cell in Gaps.md this command exists
    // to replace.
    assert_eq!(
        stdout.matches("why:").count(),
        UNPUBLISHED_KINDS.len(),
        "expected one `why:` line per unpublished kind: {stdout}"
    );
    assert_eq!(
        stdout.matches("PUBLISHED").count(),
        1,
        "exactly one kind is published by this build: {stdout}"
    );
    assert!(
        stdout.contains("8 kind(s)") && stdout.contains("1 published"),
        "the header must state the real counts: {stdout}"
    );
}

/// The one published kind really does hand back one JSON document, on
/// stdout, alone.
#[test]
fn schema_kind_error_prints_exactly_one_json_document_on_stdout() {
    let output = run_xenon(&["schema", "--kind", "error"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_of(&output));
    let stdout = stdout_of(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "stdout must be one document: {stdout:?}");
    let doc = lines[0];
    assert_eq!(
        doc,
        concat!(
            r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","#,
            r#""$id":"error-0.1.schema.json","#,
            r#""title":"Xenon structured error record (API-REQ-27)","#,
            r#""type":"object","additionalProperties":false,"#,
            r#""required":["error_version","code","name","stage","message","details"],"#,
            r#""properties":{"error_version":{"const":"0.1"},"#,
            r#""code":{"type":"integer","enum":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,99]},"#,
            r#""name":{"type":"string","enum":["XN_OK","E_INVALID_ARG","E_NOT_OPC","#,
            r#""E_MALFORMED_REQUIRED","E_RESOURCE","E_CANCELLED","E_RANGE","#,
            r#""E_UNKNOWN_OBJECT","E_MUTATION_REJECTED","E_SERIALIZE","E_FONT","#,
            r#""E_QUERY","E_BUSY","E_ENCRYPTED","E_INVALID_HANDLE","E_INTERNAL"]},"#,
            r#""stage":{"type":"string"},"message":{"type":"string"},"#,
            r#""details":{"type":"object"}}}"#
        )
    );
}

/// The "what published means here" caveat is on stderr, never on stdout
/// (CLI-REQ-3 / CLI-INV-2), and it names the three things that make the
/// word narrow: generated not shipped, no validator, CI validates nothing
/// against it.
#[test]
fn schema_publication_caveat_is_on_stderr_and_says_what_published_does_not_mean() {
    let output = run_xenon(&["schema", "--kind", "error"]);
    assert_eq!(exit_code(&output), 0);
    let stderr = stderr_of(&output);
    let stdout = stdout_of(&output);
    assert!(stderr.contains("GENERATED"), "{stderr}");
    assert!(
        stderr.contains("NOT one of Appendix E's thirteen"),
        "{stderr}"
    );
    assert!(
        stderr.contains("no JSON Schema validator is linked"),
        "{stderr}"
    );
    assert!(
        !stdout.contains("GENERATED"),
        "the caveat must not pollute the machine stream: {stdout}"
    );
}

/// **The cross-boundary check.** The published schema is only worth
/// printing if it describes errors this binary can actually produce. This
/// takes the catalog symbol out of a *real* failing invocation's stderr
/// and requires the schema's generated `name` enum to contain it -- so a
/// broken enum generation is caught by an end-to-end fact, not by a
/// same-module restatement.
#[test]
fn the_published_schemas_name_enum_contains_a_symbol_this_binary_really_emits() {
    let fixture = repo_root()
        .join("corpus")
        .join("00_smoke")
        .join("anim-timing.pptx");
    let failing = run_xenon(&[
        "timeline",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "99",
    ]);
    assert_eq!(exit_code(&failing), 2, "stdout: {}", stdout_of(&failing));
    let stderr = stderr_of(&failing);
    // `XnError`'s Display is `{name} ({stage}): {message}`, prefixed by
    // the CLI's own `xenon timeline: `.
    let symbol = stderr
        .split_whitespace()
        .find(|w| w.starts_with("E_"))
        .unwrap_or_else(|| panic!("no E_* symbol on stderr: {stderr:?}"))
        .to_string();
    assert_eq!(symbol, "E_RANGE", "stderr was: {stderr:?}");

    let schema = run_xenon(&["schema", "--kind", "error"]);
    assert_eq!(exit_code(&schema), 0);
    assert!(
        stdout_of(&schema).contains(&format!("\"{symbol}\"")),
        "the published error schema's name enum must contain {symbol:?}, the symbol this \
         binary just printed; schema was: {}",
        stdout_of(&schema)
    );
}

/// Every spec-named-but-unpublished kind: exit 2, and stderr carries that
/// kind's own reason, not a generic refusal.
#[test]
fn every_unpublished_kind_is_exit_2_with_its_own_reason() {
    for kind in UNPUBLISHED_KINDS {
        let output = run_xenon(&["schema", "--kind", kind]);
        assert_eq!(
            exit_code(&output),
            2,
            "--kind {kind} must be exit 2 (operation failed), stdout: {}",
            stdout_of(&output)
        );
        let stderr = stderr_of(&output);
        assert!(
            stderr.contains("is not published by this build"),
            "--kind {kind} stderr: {stderr:?}"
        );
        assert!(
            stderr.contains(kind),
            "--kind {kind} stderr must name the kind: {stderr:?}"
        );
        assert!(
            stdout_of(&output).is_empty(),
            "--kind {kind} must write nothing to stdout"
        );
        // The reason is the point: a bare "not published" line would be
        // no more informative than Gaps.md's own "Absent" cell.
        assert!(
            stderr.len() > 120,
            "--kind {kind} must explain why, got only: {stderr:?}"
        );
    }
}

/// Two spot-checks that the reasons are the *specific* verified ones,
/// not interchangeable boilerplate.
#[test]
fn unpublished_reasons_are_kind_specific_facts_about_this_workspace() {
    let changeset = stderr_of(&run_xenon(&["schema", "--kind", "changeset"]));
    assert!(
        changeset.contains("Engine::last_changeset returns a Rust &ChangeSet"),
        "changeset reason was: {changeset:?}"
    );
    let ir = stderr_of(&run_xenon(&["schema", "--kind", "ir"]));
    assert!(
        ir.contains("7 of that schema's ~30 leaf fields"),
        "ir reason was: {ir:?}"
    );
    assert_ne!(
        changeset, ir,
        "two kinds must not share one boilerplate reason"
    );
}

/// An invented kind is a usage error (exit 3), distinct from an
/// unpublished one (exit 2) -- and the message lists what can be asked
/// for, so the CLI stays self-describing (CLI-REQ-10's own parenthetical).
#[test]
fn an_invented_kind_is_a_usage_error_exit_3_listing_the_known_kinds() {
    let output = run_xenon(&["schema", "--kind", "definitely-not-a-kind"]);
    assert_eq!(exit_code(&output), 3, "stdout: {}", stdout_of(&output));
    let stderr = stderr_of(&output);
    assert!(stderr.contains("unknown schema kind"), "{stderr}");
    for kind in UNPUBLISHED_KINDS {
        assert!(
            stderr.contains(kind),
            "the known-kinds list must name {kind:?}: {stderr}"
        );
    }
    assert!(stderr.contains("error"), "{stderr}");
}

#[test]
fn schema_rejects_a_missing_kind_value_and_stray_arguments_exit_3() {
    for args in [
        vec!["schema", "--kind"],
        vec!["schema", "--json"],
        vec!["schema", "stray"],
    ] {
        let output = run_xenon(&args);
        assert_eq!(
            exit_code(&output),
            3,
            "{args:?} must be a usage error; stdout: {}",
            stdout_of(&output)
        );
    }
}

/// CLI-INV-2 for the one document this command can emit.
#[test]
fn schema_document_is_byte_identical_across_repeated_runs_cli_inv_2() {
    let first = run_xenon(&["schema", "--kind", "error"]);
    let second = run_xenon(&["schema", "--kind", "error"]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(first.stdout, second.stdout);
}

#[test]
fn help_text_names_the_schema_command_and_its_honest_posture() {
    let output = run_xenon(&["--help"]);
    assert_eq!(exit_code(&output), 0);
    let text = stderr_of(&output);
    assert!(text.contains("xenon schema [--kind KIND]"), "{text}");
    assert!(
        text.contains("no .schema.json file at all"),
        "--help must state the real blocker: {text}"
    );
}
