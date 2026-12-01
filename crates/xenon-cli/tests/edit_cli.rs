//! Integration tests for the actual, compiled `xenon` binary's `edit`
//! subcommand (SPEC-11 v1.9 expansion's own row: `xenon edit FILE --txn
//! TXN.json -o OUT.pptx [--changeset-out CS.json] [--dry-run]`) -- run
//! through `env!("CARGO_BIN_EXE_xenon")`, same standard `serialize_cli.rs`'s
//! own doc comment states.
//!
//! **The property this file exists to defend.** `edit` is the first CLI
//! command that can *change* the document, wired onto
//! `xenon_core::engine::Engine::apply_transaction` (DM-REQ-17/18). A CLI
//! wrapper this thin has exactly two ways to go quietly wrong: writing the
//! wrong bytes to `-o` (silently discarding an edit, or silently NOT
//! discarding one under `--dry-run`), and getting the exit-code mapping
//! backwards on the one documented case where SPEC-11 names a DIFFERENT
//! code for the identical engine failure (`--dry-run` rejection => 1,
//! every other run's rejection => the usual 2-or-3 split). Both are pinned
//! against the real compiled binary here, not just asserted in a doc
//! comment -- see this file's own sabotage-then-revert record in the
//! branch's commit message for the proof that each assertion below is
//! load-bearing.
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

/// Same per-test scratch-directory recipe `serialize_cli.rs`'s own
/// `scratch_dir` already uses (no `tempfile` crate; see that function's
/// doc comment for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xenon-cli-edit-{name}-{}", std::process::id()));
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

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"` on `/ppt/slides/slide1.xml`) -- the identical fixture
/// and shape `crates/xenon-core/src/engine.rs`'s own
/// `apply_transaction_set_run_text_is_the_same_edit_as_the_typed_call`
/// test targets. The hex is `ObjectId::derive_shape("/ppt/slides/
/// slide1.xml", 2).to_hex()`, computed once (not re-derivable from this
/// crate: `xenon_model` is not a reachable dependency here under
/// ARCH-REQ-1, so this literal is this test's only way to name a real
/// shape) and cross-checked against that engine.rs test's own passing
/// assertion, which pins the identical hex into its own expected result
/// JSON string.
const ONE_TITLE_SHAPE_HEX: &str = "5329802510274a490de252469825e827";

/// Writes `contents` to a fresh file under `dir` and returns its path,
/// used for the `--txn TXN.json` file this command reads (SPEC-11's own
/// citation names a file, not an inline flag value -- see
/// `crates/xenon-cli/src/main.rs`'s own doc comment).
fn write_txn(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).expect("write txn fixture");
    path
}

/// The library-side reference: the same transaction, applied directly
/// through `Engine::apply_transaction` on a fresh copy of the fixture, so
/// tests can assert the CLI produced the identical bytes/JSON rather than
/// a plausible-looking approximation.
fn engine_apply(fixture: &Path, txn_json: &str) -> (Vec<u8>, String) {
    let bytes = fs::read(fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    let result = engine
        .apply_transaction(txn_json)
        .expect("engine applies the same real transaction");
    (engine.document_bytes().to_vec(), result)
}

fn set_run_text_txn(text: &str) -> String {
    format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{ONE_TITLE_SHAPE_HEX}:p0:r0","text":"{text}"}}}}]}}"#
    )
}

/// The core wiring proof: the bytes this command writes to `-o` must be
/// EXACTLY what `Engine::apply_transaction` + `Engine::document_bytes`
/// produce for the identical transaction on the identical fixture -- not
/// the original input bytes, not a re-serialize through a different path.
/// Sabotage-then-revert record (this branch's commit message) breaks this
/// specific property by writing the pre-edit input bytes instead of
/// `Engine::document_bytes()` and confirms this test catches it.
#[test]
fn edit_writes_the_engines_own_post_apply_bytes() {
    let dir = scratch_dir("writes_own_bytes");
    let out = dir.join("edited.pptx");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("Xenon Rocks");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let (lib_bytes, lib_result) = engine_apply(&fixture, &txn_json);
    let cli_bytes = fs::read(&out).expect("read CLI output");
    assert_eq!(
        cli_bytes, lib_bytes,
        "-o must receive exactly Engine::document_bytes() after the same real apply_transaction call"
    );
    assert_ne!(
        cli_bytes,
        fs::read(&fixture).expect("read original fixture"),
        "sanity: the edit must actually have changed the bytes"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&lib_result),
        "human mode must print the engine's own result JSON verbatim; got stdout: {stdout:?}"
    );
}

/// CLI-REQ-3/8 machine mode: stdout carries exactly one JSON document, the
/// engine's own `apply_transaction` result verbatim (no CLI reshaping,
/// CLI-INV-1).
#[test]
fn json_mode_stdout_is_the_apply_transaction_result_verbatim() {
    let dir = scratch_dir("json_mode_verbatim");
    let out = dir.join("edited.pptx");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("Q3 Revenue");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
        "--json",
    ]);
    assert_eq!(exit_code(&output), 0);

    let (_, lib_result) = engine_apply(&fixture, &txn_json);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout,
        format!("{lib_result}\n"),
        "--json stdout must be exactly the engine's result JSON and nothing else"
    );
    assert!(
        stdout.contains(&format!("\"target\":\"{ONE_TITLE_SHAPE_HEX}:p0:r0\"")),
        "the real resolved target must appear in the result; got: {stdout:?}"
    );
}

/// `--dry-run`'s own contract (SPEC-11's own edit citation): the SAME real
/// `apply_transaction` call runs (so the result JSON is real, not
/// synthesized), but `-o` is never written and no output path is even
/// required.
#[test]
fn dry_run_prints_the_would_be_result_and_writes_nothing() {
    let dir = scratch_dir("dry_run_writes_nothing");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("Never Written");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);
    let before: Vec<_> = fs::read_dir(&dir).expect("read scratch").collect();

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
        "--json",
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after: Vec<_> = fs::read_dir(&dir).expect("read scratch").collect();
    assert_eq!(
        before.len(),
        after.len(),
        "--dry-run must not create any file anywhere"
    );

    let (_, lib_result) = engine_apply(&fixture, &txn_json);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, format!("{lib_result}\n"));
}

/// SPEC-11's own edit-citation sentence, quoted in this module's doc
/// comment: a REJECTED transaction under `--dry-run` exits **1**, distinct
/// from the general v1.9 matrix mapping (2-or-3) every other command uses.
/// This pair of tests is the one this branch's sabotage-then-revert proof
/// specifically targets: sabotaging the `--dry-run` special case breaks
/// ONLY the `_dry_run` half below, never the non-dry-run half, which is
/// exactly the asymmetry SPEC-11 documents.
#[test]
fn a_rejected_transaction_exits_2_normally_but_1_under_dry_run() {
    let dir = scratch_dir("rejected_exit_codes");
    let fixture = corpus_fixture("one-title.pptx");
    // A syntactically valid 32-hex-char target that resolves to no shape
    // on any slide of this fixture -- DM-REQ-17's own "targets resolve"
    // pre-validation refuses this as E_MUTATION_REJECTED (catalog 8),
    // never applying anything (DM-REQ-18).
    let txn_json = r#"{"ops":[{"set_run_text":{"target":"00000000000000000000000000000000:p0:r0","text":"nope"}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);

    let out = dir.join("never-written.pptx");
    let normal = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&normal),
        2,
        "a non-dry-run rejection must use the general engine-said-no mapping (2), got stderr: {}",
        String::from_utf8_lossy(&normal.stderr)
    );
    assert!(!out.exists(), "a rejected transaction must write nothing");
    let normal_stderr = String::from_utf8_lossy(&normal.stderr);
    assert!(
        normal_stderr.contains("E_MUTATION_REJECTED"),
        "CLI-REQ-2: the engine's own catalog code must be named, got: {normal_stderr:?}"
    );

    let dry_run = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
    ]);
    assert_eq!(
        exit_code(&dry_run),
        1,
        "SPEC-11's own edit citation: a --dry-run rejection exits 1, not 2; got stderr: {}",
        String::from_utf8_lossy(&dry_run.stderr)
    );
    let dry_run_stderr = String::from_utf8_lossy(&dry_run.stderr);
    assert!(
        dry_run_stderr.contains("E_MUTATION_REJECTED"),
        "the same engine record must still be named on stderr, got: {dry_run_stderr:?}"
    );
}

/// DM-REQ-17's frozen v0.1 op grammar is exactly three ops; this command
/// cannot widen it (CLI-INV-1). An op name outside that set is
/// `E_INVALID_ARG` at the `apply_transaction` stage, which
/// `xn_error_exit_code` maps to usage-error (3) outside `--dry-run` -- the
/// caller's malformed `--txn` file, not the document's fault.
#[test]
/// An op name outside the engine's op set is a usage error (exit 3) that
/// names the op the caller sent, and writes no output file.
///
/// **This test's example op has been re-pointed twice, and that is by
/// design.** It used `add_slide` -- a real primitive with no op name at the
/// time -- until DM-REQ-17's additive growth gave it one, at which point
/// the edit SUCCEEDED and this test failed on the exit code, exactly as a
/// guard should. `rotate_slide` is used now: no write primitive for it
/// exists anywhere in `xenon_model::edit`, so it cannot become an op
/// without someone writing one first.
///
/// It is also checked against the engine's own refusal, which lists every
/// op it accepts. A CLI integration test cannot import `SUPPORTED_OPS`,
/// but it can read the list the refusal prints -- so if this name ever
/// joins the set, the failure says so in plain words instead of as an
/// unexplained `0 != 3`.
fn an_op_outside_the_op_set_is_a_usage_error_naming_the_unknown_op() {
    const NOT_AN_OP: &str = "rotate_slide";
    let dir = scratch_dir("unknown_op");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = format!(r#"{{"ops":[{{"{NOT_AN_OP}":{{}}}}]}}"#);
    let txn_path = write_txn(&dir, "txn.json", &txn_json);
    let out = dir.join("never-written.pptx");

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(
        exit_code(&output),
        0,
        "{NOT_AN_OP:?} was ACCEPTED, so it has joined the op set -- re-point this \
         test at a name that is still not an op (stderr: {stderr:?})"
    );
    assert_eq!(exit_code(&output), 3, "got stderr: {stderr:?}");
    assert!(!out.exists());
    assert!(stderr.contains("E_INVALID_ARG"), "got stderr: {stderr:?}");
    assert!(
        stderr.contains(NOT_AN_OP),
        "the rejected op name should be named in the error, got: {stderr:?}"
    );

    // The refusal's own `supported_ops` list must not contain the example.
    // Read from what the engine printed, not from a copy in this file. The
    // list travels in the error record's `details`, which only `--json`
    // mode emits (on stdout); the human-mode line above is a one-line
    // summary and deliberately does not repeat a 20-plus-item list.
    let json_run = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
        "--json",
    ]);
    assert!(
        !out.exists(),
        "a refused --json run must not write output either"
    );
    let record = String::from_utf8_lossy(&json_run.stdout);
    let listed = record
        .split_once(r#""supported_ops":["#)
        .and_then(|(_, rest)| rest.split(']').next())
        .expect("the refusal must list the ops it does accept");
    assert!(
        !listed.contains(&format!("\"{NOT_AN_OP}\"")),
        "{NOT_AN_OP:?} appears in the engine's own supported_ops ({listed}); \
         re-point this test"
    );
    // And a genuine op DOES appear there, so the check above is looking at
    // a real list rather than passing against an empty one.
    assert!(
        listed.contains("\"set_run_text\""),
        "the list must contain the ops the engine accepts: {listed}"
    );
}

/// `reset_all` is real op #3 of the frozen set and needs no target --
/// applying it to an as-opened session is a no-op mutation that still
/// exercises the real dispatch path, and its `dirty_parts` is always `[]`
/// (`Engine::apply_transaction`'s own doc comment).
#[test]
fn reset_all_applies_and_reports_empty_dirty_parts() {
    let dir = scratch_dir("reset_all");
    let out = dir.join("edited.pptx");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = r#"{"ops":[{"reset_all":{}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
        "--json",
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout,
        "{\"result_version\":\"0.1\",\"applied\":[{\"op\":\"reset_all\"}],\"dirty_parts\":[]}\n"
    );
    assert_eq!(
        fs::read(&out).expect("read CLI output"),
        fs::read(&fixture).expect("read fixture"),
        "reset_all on an as-opened session changes nothing"
    );
}

/// `--changeset-out` is a real SPEC-11-named flag this command does not
/// implement (see `crates/xenon-cli/src/main.rs`'s own doc comment for the
/// two independent reasons) -- it must be rejected as usage error, never
/// silently accepted and ignored.
#[test]
fn changeset_out_is_rejected_as_an_unrecognized_flag() {
    let dir = scratch_dir("changeset_out_rejected");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("irrelevant");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);
    let cs = dir.join("cs.json");

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
        "--changeset-out",
        cs.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(!cs.exists());
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Checked against the FIRST LINE specifically ("xenon edit: <e>"), not
    // `stderr` as a whole: every usage error also prints the full `USAGE`
    // block underneath, which itself separately documents (in its own
    // "edit reaches Engine::apply_transaction..." paragraph) that
    // --changeset-out is "not implemented" -- so a naive `stderr.contains`
    // check would stay true even if the specific per-flag error message
    // were replaced by the generic "unrecognized flag" text, which is
    // exactly the failure mode this test exists to catch. (Caught for
    // real during this branch's own sabotage-then-revert pass: an earlier
    // version of this assertion checked `stderr` as a whole and stayed
    // green after sabotaging away the specific error arm, because it was
    // silently satisfied by that unrelated USAGE-block sentence instead.)
    let first_line = stderr.lines().next().unwrap_or("");
    assert!(
        first_line.contains("--changeset-out"),
        "the specific error line should name the rejected flag, got: {first_line:?}"
    );
    assert!(
        first_line.contains("not implemented"),
        "the specific error line should say plainly that this flag is not \
         implemented, not just that it is unrecognized (checked against the \
         first stderr line only, since the USAGE block printed underneath \
         separately mentions --changeset-out and would otherwise mask a \
         regression here) -- got: {first_line:?}"
    );
}

/// `--dry-run` and `-o` are mutually exclusive (mirrors `serialize`'s own
/// `--check`-vs`-o` contract, `serialize_cli.rs`'s
/// `check_with_out_is_a_usage_error`).
#[test]
fn dry_run_with_out_is_a_usage_error() {
    let dir = scratch_dir("dry_run_with_out");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("irrelevant");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);
    let out = dir.join("never.pptx");

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(!out.exists());
}

/// Neither `--dry-run` nor `-o` leaves the command with nothing to do with
/// the post-apply bytes (mirrors `serialize_cli.rs`'s
/// `neither_out_nor_check_is_a_usage_error`).
#[test]
fn neither_out_nor_dry_run_is_a_usage_error() {
    let dir = scratch_dir("neither_out_nor_dry_run");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = set_run_text_txn("irrelevant");
    let txn_path = write_txn(&dir, "txn.json", &txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // First line only, not `stderr` as a whole: the full USAGE block
    // printed underneath every usage error separately mentions
    // "--dry-run" several times (the command's own usage line and its
    // flag description), which would keep this assertion trivially true
    // even if the specific required-output-target error message changed
    // to something that no longer names `--dry-run` as the alternative --
    // the same masking failure mode this file's own
    // `changeset_out_is_rejected_as_an_unrecognized_flag` test doc
    // comment records catching for real.
    let first_line = stderr.lines().next().unwrap_or("");
    assert!(first_line.contains("--dry-run"), "got: {first_line:?}");
}

/// `--txn` is required.
#[test]
fn missing_txn_flag_is_a_usage_error() {
    let fixture = corpus_fixture("one-title.pptx");
    let output = run_xenon(&["edit", fixture.to_str().expect("utf8 path"), "--dry-run"]);
    assert_eq!(exit_code(&output), 3);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // First line only -- same masking risk as above: the USAGE block's
    // own `--txn TXN.json` flag row would otherwise satisfy this
    // assertion regardless of the specific error message.
    let first_line = stderr.lines().next().unwrap_or("");
    assert!(first_line.contains("--txn"), "got: {first_line:?}");
}

/// v1.9 exit-code matrix, slot 2: the engine looked at real input and said
/// no (mirrors `serialize_cli.rs`'s
/// `a_non_opc_input_is_an_engine_error_naming_its_catalog_code`).
#[test]
fn a_non_opc_input_is_an_engine_error_naming_its_catalog_code() {
    let dir = scratch_dir("non_opc_input");
    let fixture = repo_root().join("Cargo.toml");
    let txn_json = r#"{"ops":[{"reset_all":{}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
    ]);
    assert_eq!(exit_code(&output), 2);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC"),
        "CLI-REQ-2: exit-2 failures name the E_* code, got: {stderr:?}"
    );
}

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document -- the identical gap `open_cli.rs`/`inspect_cli.rs`/
/// `verify_cli.rs`/`serialize_cli.rs` each pin closed, checked here for
/// `edit`'s own `open_engine_for` failure branch (the `Package::open`
/// failure, not the later `apply_transaction` rejection covered by
/// `a_rejected_transaction_exits_2_normally_but_1_under_dry_run` below).
/// `a_non_opc_input_is_an_engine_error_naming_its_catalog_code` below (no
/// `--json`) already pins the unchanged stderr line and exit code.
#[test]
fn json_mode_non_opc_input_emits_an_error_0_1_record_on_stdout_exit_2() {
    let dir = scratch_dir("non_opc_input_json");
    let fixture = repo_root().join("Cargo.toml");
    let txn_json = r#"{"ops":[{"reset_all":{}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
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
    assert!(doc.contains(r#""stage":"open""#), "got: {doc:?}");
    assert!(doc.ends_with(r#""details":{}}"#), "got: {doc:?}");
}

/// The identical error-0.1-on-stdout gap, but for the SECOND `edit`
/// failure branch -- a real `apply_transaction` rejection, past a
/// successfully opened package. Uses the same rejected-target fixture
/// `a_rejected_transaction_exits_2_normally_but_1_under_dry_run` already
/// establishes is a real `E_MUTATION_REJECTED` rejection, checked non-
/// -dry-run (exit 2) here since that is the general mapping every other
/// command's own `--json` error record test in this branch checks against.
#[test]
fn json_mode_rejected_transaction_emits_an_error_0_1_record_on_stdout_exit_2() {
    let dir = scratch_dir("rejected_json");
    let fixture = corpus_fixture("one-title.pptx");
    let txn_json = r#"{"ops":[{"set_run_text":{"target":"00000000000000000000000000000000:p0:r0","text":"nope"}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);
    let out = dir.join("never-written.pptx");

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
        "--json",
    ]);
    assert_eq!(exit_code(&output), 2);
    assert!(!out.exists());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("E_MUTATION_REJECTED"), "got: {stderr:?}");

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
    assert!(
        doc.contains(r#""name":"E_MUTATION_REJECTED""#),
        "got: {doc:?}"
    );
}

/// v1.9 exit-code matrix, slot 4: `FILE` itself could not be read, so the
/// engine never saw it.
#[test]
fn missing_input_file_is_an_io_error() {
    let dir = scratch_dir("missing_input");
    let missing = dir.join("no-such-deck.pptx");
    let txn_json = r#"{"ops":[{"reset_all":{}}]}"#;
    let txn_path = write_txn(&dir, "txn.json", txn_json);

    let output = run_xenon(&[
        "edit",
        missing.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "--dry-run",
    ]);
    assert_eq!(exit_code(&output), 4);
}

/// v1.9 exit-code matrix, slot 4 again: `--txn` itself could not be read,
/// distinct from `FILE` -- both are this crate's own I/O, neither ever
/// reaches the engine.
#[test]
fn missing_txn_file_is_an_io_error() {
    let dir = scratch_dir("missing_txn");
    let fixture = corpus_fixture("one-title.pptx");
    let missing_txn = dir.join("no-such-txn.json");

    let output = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        missing_txn.to_str().expect("utf8 path"),
        "--dry-run",
    ]);
    assert_eq!(exit_code(&output), 4);
}
