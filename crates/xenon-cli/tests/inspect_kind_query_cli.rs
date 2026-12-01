//! Integration tests for `xenon inspect`'s `--kind K` / `--query JSON` /
//! `--paginate` flags (SPEC-11 v1.9 EXPANSION's own `xenon inspect FILE
//! [--query JSON | --kind K ...] [--paginate]` grammar line, wired to
//! `xenon_core::engine::Engine::model_view` -- see
//! `crates/xenon-cli/src/main.rs`'s own top-of-file doc comment, the
//! entries closing first the `--kind`/`--query` gap and later the
//! `--paginate` one, for the full reasoning). Kept in its own file, same
//! reason `render_thumb_edge_cli.rs`'s own doc comment gives for
//! splitting from `render_cli.rs`: this file's edits stay disjoint from
//! the pre-existing `inspect_cli.rs`, which is left completely untouched
//! and still exercises (and pins) the no-flag fixed-view behavior this
//! file's own flags must not disturb.
//!
//! **The `--paginate` section's own real-binary NDJSON tests** check App
//! L C.12's framing rules (`start` first, `done` last exactly once,
//! `"event"` on every line, `done.exit` equal to the real process exit
//! code) the same way every other assertion in this file checks JSON
//! shape: string-level (`.starts_with`/`.contains`/`.lines()`), not
//! through a JSON parser -- this workspace has none (`crate::json`'s own
//! module doc comment), and the CLI itself is forbidden from interpreting
//! engine JSON (CLI-INV-1), so a test that did materialize a JSON tree
//! here would test a capability the CLI does not (and must not) have.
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

/// **Updated deliberately**, now that `--paginate` is implemented
/// (main.rs's own doc comment closes the gap this test used to pin as
/// "unimplemented, stated rather than silently dropped" -- the exact
/// wording the old version of this test's own doc comment quoted). `--kind
/// meta` names a real, recognized **scalar** kind (App L C.14: "single
/// check (scalar kinds)") -- `"meta"`'s own response never carries a
/// `total` field a page loop could key off, so `--paginate` combined with
/// it is *still* a usage error, exit 3 -- but for a new, different reason
/// than before (`--paginate`'s own scalar-kind rejection, not "unrecognized
/// flag": `--paginate` is a recognized flag now). The `--kind`/`--paginate`
/// combination that used to prove "not implemented" now proves the
/// opposite: `--paginate` is real, and this specific combination is one of
/// its two documented usage-error cases.
#[test]
fn inspect_paginate_on_a_scalar_kind_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "meta",
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("--paginate") && stderr.contains("meta"),
        "usage error must name both the flag and the offending kind: {stderr:?}"
    );
    assert!(
        stdout_str(&output).is_empty(),
        "a usage error must produce no stdout at all, not even a partial \
         NDJSON stream: {:?}",
        stdout_str(&output)
    );
}

/// The identical scalar-kind rejection, reached through `--query` instead
/// of `--kind` -- proving the gate applies to both halves of SPEC-11's own
/// `--query JSON | --kind K` alternative, not just the plain-string
/// `--kind` path that happens to need no JSON parsing at all.
#[test]
fn inspect_paginate_on_a_scalar_kind_via_query_is_also_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--query",
        r#"{"kind":"slide","index":0}"#,
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    assert!(stdout_str(&output).is_empty());
}

/// `--paginate`'s own eligibility gate does not distinguish "a real
/// scalar kind" from "not a recognized kind at all" (main.rs's own doc
/// comment: deriving that distinction would be a second, driftable copy
/// of the engine's own kind-validity list) -- so an unrecognized `--kind`
/// value combined with `--paginate` is *still* the CLI's own usage-error
/// rejection (exit 3), not the engine's `E_QUERY` (exit 2) the identical
/// unrecognized value gets without `--paginate`
/// (`inspect_kind_unknown_value_is_an_operation_error_exit_2_naming_e_query`,
/// above): the query never reaches the engine at all in this case.
#[test]
fn inspect_paginate_on_an_unrecognized_kind_is_a_usage_error_not_the_engines_e_query() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "not-a-real-kind",
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    // Not `!stderr.contains("E_QUERY")` -- the appended `{USAGE}` block
    // mentions "E_QUERY" itself, in `--kind`'s own unrelated help text
    // ("the engine ... reports E_QUERY with the supported list"), so that
    // bare substring is present in *every* usage error's stderr and would
    // make this assertion vacuous. What must be absent is the real
    // engine error's own `Display` shape (`XnError`'s `"{name} ({stage}):
    // {message}"`, e.g. `"E_QUERY (model_view): ..."`) -- proof the query
    // never actually reached `Engine::model_view` at all.
    assert!(!stderr_str(&output).contains("E_QUERY (model_view)"));
}

/// `--paginate` alone, with neither `--kind` nor `--query`, has no kind to
/// page over at all -- the fixed default view is not a `model_view` shape,
/// paginated or not -- so this is a usage error too, exit 3.
#[test]
fn inspect_paginate_without_kind_or_query_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 3, "stderr: {}", stderr_str(&output));
    let stderr = stderr_str(&output);
    assert!(
        stderr.contains("--paginate") && stderr.contains("--kind") && stderr.contains("--query"),
        "usage error must explain --paginate needs --kind or --query: {stderr:?}"
    );
    assert!(stdout_str(&output).is_empty());
}

/// App L C.12's NDJSON framing rules (restated in SPEC-11's own
/// "Self-contained machine-output contract" section), checked against a
/// real `--paginate` run: `start` first, `done` last exactly once, every
/// line carries `"event"`, and `done`'s own `"exit"` field equals the
/// real process exit code.
#[test]
fn inspect_paginate_ndjson_framing_invariants_hold() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
        "--paginate",
    ]);
    let code = exit_code(&output);
    assert_eq!(code, 0, "stderr: {}", stderr_str(&output));
    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines.len() >= 2,
        "expected at least a start and a done frame, got: {lines:?}"
    );

    for line in &lines {
        assert!(
            line.contains("\"event\":"),
            "CLI-REQ-8: every NDJSON line must carry \"event\": {line:?}"
        );
    }

    assert!(
        lines[0].starts_with(r#"{"event":"start""#),
        "the start frame must come first: {:?}",
        lines[0]
    );

    let done_count = lines
        .iter()
        .filter(|l| l.contains("\"event\":\"done\""))
        .count();
    assert_eq!(done_count, 1, "exactly one done frame: {lines:?}");
    let last = *lines.last().expect("non-empty stdout");
    assert!(
        last.contains("\"event\":\"done\""),
        "the done frame must come last: {lines:?}"
    );
    assert!(
        last.contains(&format!("\"exit\":{code}")),
        "done.exit must equal the real process exit code {code}: {last:?}"
    );
}

/// The property `--paginate` exists to prove: a real, multi-item result
/// (`minimal.pptx`'s real 11-part inventory, `INSPECT_PAGE_SIZE == 10` in
/// `crates/xenon-cli/src/main.rs`) is split across more than one `"page"`
/// frame, not flattened back into a single document -- and every page
/// frame's own `"data"` field is the *exact* `Engine::model_view` response
/// for that page's own `offset`/`limit`, checked against the same
/// library-side reference every other test in this file uses.
#[test]
fn inspect_paginate_splits_a_multi_item_document_result_across_page_frames() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();

    let page_lines: Vec<&str> = lines
        .iter()
        .filter(|l| l.contains("\"event\":\"page\""))
        .copied()
        .collect();
    assert_eq!(
        page_lines.len(),
        2,
        "minimal.pptx's real 11-part inventory at page size 10 must split \
         into exactly two pages (10 then 1): {lines:?}"
    );

    let expected_page0 =
        engine_model_view(&fixture, r#"{"kind":"document","offset":0,"limit":10}"#);
    let expected_page1 =
        engine_model_view(&fixture, r#"{"kind":"document","offset":10,"limit":10}"#);
    assert_eq!(
        page_lines[0],
        format!(r#"{{"event":"page","index":0,"data":{expected_page0}}}"#),
        "page 0 frame must carry the exact engine response for offset:0,limit:10"
    );
    assert_eq!(
        page_lines[1],
        format!(r#"{{"event":"page","index":1,"data":{expected_page1}}}"#),
        "page 1 frame must carry the exact engine response for offset:10,limit:10"
    );

    // `done.pages` must equal the number of real page frames emitted.
    let last = *lines.last().expect("non-empty stdout");
    assert!(
        last.starts_with(r#"{"event":"done","pages":2,"exit":0}"#),
        "{last:?}"
    );
}

/// `--paginate` works identically through `--query` as through `--kind`
/// (SPEC-11's own grammar treats them as two spellings of the same
/// envelope) -- checked here by proving the two invocations for the
/// equivalent one-field query produce byte-identical NDJSON streams, not
/// just "both succeed".
#[test]
fn inspect_paginate_via_query_matches_paginate_via_kind_byte_for_byte() {
    let fixture = corpus_fixture("minimal.pptx");
    let via_kind = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
        "--paginate",
    ]);
    let via_query = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--query",
        r#"{"kind":"document"}"#,
        "--paginate",
    ]);
    assert_eq!(exit_code(&via_kind), 0, "stderr: {}", stderr_str(&via_kind));
    assert_eq!(
        exit_code(&via_query),
        0,
        "stderr: {}",
        stderr_str(&via_query)
    );
    assert_eq!(stdout_str(&via_kind), stdout_str(&via_query));
}

/// `"diagnostics"` never has a nonempty result reached through `xenon
/// inspect` specifically -- this command never calls `Engine::verify`
/// (`inspect_kind_diagnostics_matches_engine_model_view_json_exactly`,
/// above, already establishes this for the non-paginated path) -- so
/// `--paginate` on it always sees `total:0` on its first and only call,
/// and therefore always produces exactly one (empty) page frame plus
/// done, never looping.
#[test]
fn inspect_paginate_diagnostics_kind_is_always_a_single_empty_page_via_inspect() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "diagnostics",
        "--paginate",
    ]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_str(&output));
    let stdout = stdout_str(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    let page_lines: Vec<&str> = lines
        .iter()
        .filter(|l| l.contains("\"event\":\"page\""))
        .copied()
        .collect();
    assert_eq!(page_lines.len(), 1, "{lines:?}");
    assert!(
        page_lines[0].contains(r#""total":0"#),
        "{:?}",
        page_lines[0]
    );
    let last = *lines.last().expect("non-empty stdout");
    assert!(
        last.starts_with(r#"{"event":"done","pages":1,"exit":0}"#),
        "{last:?}"
    );
}

/// `--paginate`'s NDJSON output does not change shape under `--json` --
/// the same "no separate human form exists to switch away from" posture
/// `inspect_kind_json_flag_is_a_no_op_on_stdout` already pins for
/// `--kind` alone, checked here for `--paginate` specifically since
/// main.rs's own doc comment states this is a deliberate, not inherited,
/// design choice.
#[test]
fn inspect_paginate_json_flag_is_a_no_op_on_stdout() {
    let fixture = corpus_fixture("minimal.pptx");
    let without_json = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
        "--paginate",
    ]);
    let with_json = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--kind",
        "document",
        "--paginate",
        "--json",
    ]);
    assert_eq!(exit_code(&without_json), 0);
    assert_eq!(exit_code(&with_json), 0);
    assert_eq!(stdout_str(&without_json), stdout_str(&with_json));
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
