//! Integration tests for the actual, compiled `xenon` binary's `timeline`
//! subcommand (SPEC-11's own command-reference row `xenon timeline
//! <file>` / `--slide <n>` / "IR JSON") -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, the same "exercise exactly what a real
//! invocation of the CLI produces" standard `open_cli.rs`/`inspect_cli.rs`/
//! `render_cli.rs` already follow, in a separate file so this run's edits
//! stay disjoint from those pre-existing files.
//!
//! The fixture is `corpus/00_smoke/anim-timing.pptx`, the same one
//! `crates/xenon-core/tests/compile_timeline_e2e.rs` uses. Two of its
//! properties do real work here: its `p:sldIdLst` is deliberately authored
//! in **reversed** file order (so presentation-order index 0 is
//! `slide2.xml`, which authors no `p:timing`, and index 1 is `slide1.xml`,
//! which carries the whole animation), and it has exactly two slides. The
//! first makes a slide-addressing bug loud rather than silent; the second
//! gives `--slide 3` a real out-of-range path.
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

/// Same per-test scratch-directory recipe `open_cli.rs`/`inspect_cli.rs`
/// already use (no `tempfile` crate; see those functions' own doc
/// comments for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xenon-cli-timeline-test-{name}-{}",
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

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn animated_fixture_arg() -> String {
    corpus_fixture("anim-timing.pptx")
        .to_str()
        .expect("utf8 path")
        .to_string()
}

/// Every `"object_id":"…"` value in the document, in order of appearance.
fn object_ids(doc: &str) -> Vec<String> {
    doc.split("\"object_id\":\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .map(str::to_string)
        .collect()
}

/// The whole point of the command, in one assertion: the exact IR bytes a
/// real `xenon timeline` invocation writes to stdout for a real `.pptx`
/// carrying a real `<p:timing>` block.
///
/// This is an exact string equality over everything except the two
/// `ObjectId` hexes, which are substituted back in from the output itself
/// after being checked for shape and distinctness. They are not recomputed
/// here because `xenon-cli` may only depend on `xenon-core` (ARCH-REQ-1,
/// `crates/xenon-core/tests/layer_check.rs`), so this test cannot call
/// `xenon_model::object_id::ObjectId::derive_shape` the way
/// `compile_timeline_e2e.rs` does -- and their exact values are already
/// pinned there, at the layer that owns them.
///
/// What the equality pins that a `contains` check would not: node order
/// (`n10`/`n11`/`n12` follow `n9`, so a string sort would fail here), key
/// order inside every node, the `slide` field's 0-based value for a
/// 1-based `--slide 2`, `span_end_ms`, the AC-REQ-2 `"target":null` row,
/// the `approx:"unmapped_element"` opaque row, and diagnostic order.
#[test]
fn timeline_emits_the_exact_ir_document_the_engine_compiled() {
    let output = run_xenon(&["timeline", &animated_fixture_arg(), "--slide", "2"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr_of(&output));
    let stdout = stdout_of(&output);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "SPEC-11 single-document contract: stdout must be one JSON document, got: {stdout:?}"
    );
    let doc = lines[0];

    let ids = object_ids(doc);
    assert_eq!(
        ids.len(),
        3,
        "this fixture resolves exactly three animation targets, got {ids:?}"
    );
    for id in &ids {
        assert_eq!(id.len(), 32, "object_id {id:?} must be 32 hex chars");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "object_id {id:?} must be lowercase hex"
        );
    }
    // n6 and n7 both target `cNvPr id="2"`; n10 targets `cNvPr id="3"`.
    // A serializer that reused one id everywhere would pass a
    // "32 hex chars" check but fail this pairing.
    assert_eq!(ids[0], ids[1], "n6 and n7 target the same shape");
    assert_ne!(ids[1], ids[2], "n10 targets a different shape from n7");
    let shape2 = &ids[0];
    let shape3 = &ids[2];

    let expected = format!(
        concat!(
            r#"{{"ir_version":"0.1","slide":1,"span_end_ms":2500,"nodes":["#,
            r#"{{"id":"n1","kind":"par","start_ms":0,"ctn_id":1,"node_type":"tmRoot","duration_ms":"indefinite","children":["n2"]}},"#,
            r#"{{"id":"n2","kind":"seq","start_ms":0,"ctn_id":2,"node_type":"mainSeq","duration_ms":"indefinite","#,
            r#""nav_triggers":[{{"relation":"nav-prev"}},{{"relation":"nav-next"}}],"children":["n3","n8"]}},"#,
            r#"{{"id":"n3","kind":"par","start_ms":0,"ctn_id":3,"fill":"hold","trigger":{{"edge":"on_click"}},"children":["n4"]}},"#,
            r#"{{"id":"n4","kind":"par","start_ms":0,"ctn_id":4,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n5"]}},"#,
            r#"{{"id":"n5","kind":"par","start_ms":0,"ctn_id":5,"fill":"hold","node_type":"clickEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n6","n7"]}},"#,
            r#"{{"id":"n6","kind":"effect","element":"set","start_ms":0,"ctn_id":6,"fill":"hold","duration_ms":1,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n7","kind":"effect","element":"animEffect","start_ms":0,"ctn_id":7,"duration_ms":500,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n8","kind":"par","start_ms":500,"ctn_id":8,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":500}},"children":["n9"]}},"#,
            r#"{{"id":"n9","kind":"par","start_ms":500,"ctn_id":9,"fill":"hold","node_type":"afterEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n10","n11","n12"]}},"#,
            r#"{{"id":"n10","kind":"effect","element":"animEffect","start_ms":500,"ctn_id":10,"duration_ms":2000,"target":{{"object_id":"{shape3}"}}}},"#,
            r#"{{"id":"n11","kind":"opaque","approx":"unmapped_element","reason":"unsupported-effect:p:animClr","#,
            r#""start_ms":500,"source":{{"part":"/ppt/slides/slide1.xml"}}}},"#,
            r#"{{"id":"n12","kind":"effect","element":"set","start_ms":500,"ctn_id":12,"fill":"hold","duration_ms":1,"#,
            r#""repeat":{{"count_x1000":2000}},"target":null}}"#,
            r#"],"diagnostics":["#,
            r#"{{"class":"unsupported-feature","detail":"unmapped timing element p:animClr"}},"#,
            r#"{{"class":"broken-reference","detail":"p:spTgt@spid=99 does not resolve to a shape on this slide"}}"#,
            r#"]}}"#
        ),
        shape2 = shape2,
        shape3 = shape3,
    );
    assert_eq!(doc, expected);
}

/// `--slide N` is 1-based on the command line and 0-based inside the
/// document -- both halves pinned at once, on a fixture where the two
/// slides produce visibly different documents.
///
/// This is the test that fails if the `- 1` conversion in `run_timeline`
/// is dropped, doubled, or replaced by a `saturating_sub`: `--slide 1`
/// would then compile the animated slide (or panic), and `--slide 2` would
/// run off the end.
#[test]
fn timeline_slide_flag_is_one_based_and_the_documents_own_index_stays_zero_based() {
    let fixture = animated_fixture_arg();

    let first = run_xenon(&["timeline", &fixture, "--slide", "1"]);
    assert_eq!(exit_code(&first), 0, "stderr: {}", stderr_of(&first));
    // Presentation-order slide 0 is `slide2.xml`, which authors no
    // `p:timing` at all -- spec08's "empty timing -> IR with no nodes"
    // edge case, still versioned, and reporting the 0-based index the
    // engine was called with rather than the 1 the user typed.
    assert_eq!(
        stdout_of(&first).lines().next().unwrap(),
        r#"{"ir_version":"0.1","slide":0,"span_end_ms":null,"nodes":[],"diagnostics":[]}"#
    );

    let second = run_xenon(&["timeline", &fixture, "--slide", "2"]);
    assert_eq!(exit_code(&second), 0, "stderr: {}", stderr_of(&second));
    let doc = stdout_of(&second);
    assert!(
        doc.starts_with(r#"{"ir_version":"0.1","slide":1,"span_end_ms":2500,"nodes":[{"#),
        "--slide 2 must compile presentation-order slide 1, the animated one; got: {doc}"
    );
}

/// Omitting `--slide` selects the first slide -- byte-identical to
/// `--slide 1`, not merely "some document".
#[test]
fn timeline_defaults_to_the_first_slide() {
    let fixture = animated_fixture_arg();
    let defaulted = run_xenon(&["timeline", &fixture]);
    let explicit = run_xenon(&["timeline", &fixture, "--slide", "1"]);
    assert_eq!(
        exit_code(&defaulted),
        0,
        "stderr: {}",
        stderr_of(&defaulted)
    );
    assert_eq!(exit_code(&explicit), 0);
    assert_eq!(defaulted.stdout, explicit.stdout);
}

/// CLI-REQ-3 / CLI-INV-2 / SPEC-11's single-document contract: the whole
/// partial-IR caveat lives on stderr, and stdout carries the document and
/// nothing else. A regression that "helpfully" prefixed the JSON with a
/// warning line would break every `jq` pipeline; this pins that it cannot.
#[test]
fn timeline_stdout_is_only_the_document_and_the_caveat_is_on_stderr() {
    let output = run_xenon(&["timeline", &animated_fixture_arg(), "--slide", "2"]);
    assert_eq!(exit_code(&output), 0);
    let stdout = stdout_of(&output);
    let stderr = stderr_of(&output);

    assert_eq!(stdout.lines().count(), 1, "stdout was: {stdout:?}");
    assert!(
        stdout.starts_with('{'),
        "stdout must be the JSON document: {stdout:?}"
    );
    assert!(
        !stdout.contains("PARTIAL"),
        "the caveat must not touch stdout: {stdout:?}"
    );

    // The caveat must actually say the two things that make it a caveat:
    // that the document is partial, and which fields are missing.
    assert!(stderr.contains("PARTIAL IR"), "stderr was: {stderr:?}");
    assert!(
        stderr.contains("Appendix E section 3"),
        "stderr was: {stderr:?}"
    );
    for absent in [
        "transition",
        "edges",
        "media_deps",
        "effect",
        "class",
        "delay_ms",
        "dir",
        "iterate",
        "autoreverse",
    ] {
        assert!(
            stderr.contains(absent),
            "stderr caveat must name the absent field {absent:?}; got: {stderr:?}"
        );
    }
}

/// Anti-drift: the CLI's hand-maintained coverage note must keep naming
/// exactly the fields `crates/xenon-core/src/timeline.rs`'s own module doc
/// comment says the serializer cannot emit.
///
/// The CLI cannot compute that list (it does not compile timelines), so
/// the note is a copy; a copy with no test is a copy that rots. This reads
/// the real source file, extracts the "does **not** emit …, and it cannot"
/// sentence, and requires the two lists to agree in both directions --
/// so a future run that teaches the serializer to emit `delay_ms` and
/// updates its own doc comment will fail here until the CLI note is
/// updated too.
#[test]
fn timeline_coverage_note_matches_the_serializer_module_doc_comment() {
    let source = fs::read_to_string(
        repo_root()
            .join("crates")
            .join("xenon-core")
            .join("src")
            .join("timeline.rs"),
    )
    .expect("read crates/xenon-core/src/timeline.rs");

    // Flatten the doc comment: strip the `//!` prefixes, the markdown
    // emphasis/code markers, and the newlines, so the sentence can be
    // matched regardless of where it happens to wrap or which words
    // happen to be bolded.
    let flattened: String = source
        .lines()
        .take_while(|l| l.starts_with("//!") || l.trim().is_empty())
        .map(|l| l.trim_start_matches("//!").trim())
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['`', '*'], "");

    let start = flattened
        .find("not emit")
        .expect("timeline.rs's doc comment must still say what it does not emit");
    let end = flattened[start..]
        .find("and it cannot")
        .expect("the 'does not emit ..., and it cannot' sentence must still be there")
        + start;
    let sentence = &flattened[start..end];

    let cli_absent_list = [
        "transition",
        "edges",
        "media_deps",
        "effect",
        "class",
        "delay_ms",
        "dir",
        "iterate",
        "autoreverse",
    ];

    // Direction 1: everything the CLI claims is absent is claimed absent
    // by the serializer too.
    for field in cli_absent_list {
        assert!(
            sentence.contains(field),
            "the CLI note names {field:?} as absent, but timeline.rs's own list does not: \
             {sentence:?}"
        );
    }
    // Direction 2: the serializer's list contains nothing the CLI note
    // omits. The sentence is a comma-separated list ending in "or X"
    // followed by the comma that introduces "and it cannot", so trimming
    // that trailing comma leaves one separator per gap: N items => N-1
    // commas.
    let serializer_items = sentence.trim().trim_end_matches(',').matches(',').count() + 1;
    assert_eq!(
        serializer_items,
        cli_absent_list.len(),
        "timeline.rs now lists {serializer_items} unfilled fields but the CLI note lists {}; \
         update TIMELINE_COVERAGE_NOTE in crates/xenon-cli/src/main.rs. Sentence: {sentence:?}",
        cli_absent_list.len()
    );

    // And the "seven of them" coverage claim the CLI note repeats as
    // "fills 7 of ... ~30 leaf fields" must still be what timeline.rs
    // says.
    assert!(
        flattened.contains("This emitter fills seven of them"),
        "timeline.rs no longer claims to fill seven fields; the CLI note's \"fills 7\" is stale"
    );
}

/// An out-of-range slide is an engine finding, not a usage error: exit 2,
/// with the catalog symbol on stderr (CLI-REQ-2). This is also the one
/// place in this binary where an `XnError`'s own `Display` reaches a user
/// -- see `crates/xenon-core/src/error.rs`'s own doc comments, corrected
/// this run to say so.
#[test]
fn timeline_out_of_range_slide_is_an_engine_finding_exit_2_naming_e_range() {
    let output = run_xenon(&["timeline", &animated_fixture_arg(), "--slide", "3"]);
    assert_eq!(exit_code(&output), 2, "stdout: {}", stdout_of(&output));
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("E_RANGE"),
        "CLI-REQ-2: exit-2 failures name an E_* code on stderr, got: {stderr:?}"
    );
    // `XnError`'s Display is `{name} ({stage}): {message}` -- pin the
    // stage too, so this really is the catalog record's projection and not
    // a hand-written string that happens to contain "E_RANGE".
    assert!(
        stderr.contains("E_RANGE (api.validate):"),
        "expected XnError's own Display shape, got: {stderr:?}"
    );
    assert!(
        stdout_of(&output).is_empty(),
        "a failed timeline must write nothing to stdout"
    );
}

/// `--slide 0` cannot mean anything under a 1-based grammar and is caught
/// by this command's own parser before any engine work -- the v1.9
/// exit-code matrix's category 3.
#[test]
fn timeline_slide_zero_is_a_usage_error_exit_3() {
    let output = run_xenon(&["timeline", &animated_fixture_arg(), "--slide", "0"]);
    assert_eq!(exit_code(&output), 3, "stdout: {}", stdout_of(&output));
    let stderr = stderr_of(&output);
    assert!(stderr.contains("1-based"), "got: {stderr:?}");
    assert!(
        stdout_of(&output).is_empty(),
        "a usage error must write nothing to stdout"
    );
}

#[test]
fn timeline_rejects_unknown_flags_and_extra_positionals_exit_3() {
    let fixture = animated_fixture_arg();
    for args in [
        vec!["timeline", fixture.as_str(), "--json"],
        vec!["timeline", fixture.as_str(), fixture.as_str()],
        vec!["timeline"],
        vec!["timeline", fixture.as_str(), "--slide"],
        vec!["timeline", fixture.as_str(), "--slide", "not-a-number"],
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

#[test]
fn timeline_nonexistent_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("timeline_nonexistent_file");
    let missing = dir.join("does-not-exist.pptx");
    let output = run_xenon(&["timeline", missing.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 4, "stdout: {}", stdout_of(&output));
    assert!(
        stderr_of(&output).contains("cannot read"),
        "got: {}",
        stderr_of(&output)
    );
}

/// Bytes that are not a package at all fail inside the engine (exit 2),
/// not in the file reader (exit 4) -- the two categories the v1.9 matrix
/// separates.
#[test]
fn timeline_on_bytes_that_are_not_a_package_is_exit_2() {
    let dir = scratch_dir("timeline_not_a_package");
    let junk = dir.join("junk.pptx");
    fs::write(&junk, b"not a zip file at all").expect("write junk");
    let output = run_xenon(&["timeline", junk.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 2, "stdout: {}", stdout_of(&output));
    assert!(
        stderr_of(&output).contains("E_NOT_OPC"),
        "got: {}",
        stderr_of(&output)
    );
}

/// CLI-INV-2: same input + flags => byte-identical stdout.
#[test]
fn timeline_stdout_is_byte_identical_across_repeated_runs_cli_inv_2() {
    let fixture = animated_fixture_arg();
    let first = run_xenon(&["timeline", &fixture, "--slide", "2"]);
    let second = run_xenon(&["timeline", &fixture, "--slide", "2"]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(first.stdout, second.stdout);
}

/// `--help` has to carry the same disclosure the stderr caveat does --
/// a user deciding whether to depend on this command reads `--help`
/// first, before ever running it against a deck.
#[test]
fn help_text_names_the_command_its_partial_ir_and_its_slide_base() {
    let output = run_xenon(&["--help"]);
    assert_eq!(exit_code(&output), 0);
    // `--help` writes to stderr in this binary (pre-existing behavior,
    // see `main`'s own dispatcher arm).
    let text = stderr_of(&output);
    assert!(text.contains("xenon timeline FILE [--slide N]"), "{text}");
    assert!(text.contains("PARTIAL"), "{text}");
    assert!(text.contains("7 of Appendix E"), "{text}");
    assert!(
        text.contains("transition, edges, media_deps"),
        "--help must name the absent fields: {text}"
    );
    assert!(
        text.contains("1-based"),
        "--help must state the --slide base: {text}"
    );
}
