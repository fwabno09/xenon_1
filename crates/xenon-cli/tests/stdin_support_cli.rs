//! Integration tests for CLI-REQ-9 stdin support (`-` for `FILE`) across the
//! seven subcommands whose `FILE` argument names a `.pptx` package to read:
//! `render`, `open`, `inspect`, `verify`, `thumbnails`, `serialize`, `edit`.
//! Run through the actual compiled `xenon` binary
//! (`env!("CARGO_BIN_EXE_xenon")`), the same "exercise exactly what a real
//! invocation of the CLI produces" standard every other `*_cli.rs` file in
//! this directory already holds itself to.
//!
//! **What this file pins.** All seven commands share one helper,
//! `read_input_bytes` (`crates/xenon-cli/src/main.rs`): `fs::read(path)`
//! unless `path == "-"`, in which case it is `io::stdin().read_to_end(...)`
//! instead. Every success-path test below pipes the identical real
//! `.pptx` bytes a sibling file-path invocation reads from disk, and
//! asserts the two runs produced identical output (the bytes written to
//! `-o`, or stdout, whichever the command's own doc comment states is the
//! invariant worth pinning) -- not merely that the stdin run "did
//! something", but that it did the SAME thing the file-path run of the
//! identical bytes did. The error-path tests pin the other half of the
//! shared helper's contract: an empty/invalid stdin stream reaches the
//! identical downstream engine error an empty/corrupt on-disk file
//! already does, not a new ad hoc failure mode -- checked by running BOTH
//! forms with byte-identical input and asserting byte-identical exit code
//! and stderr (every error line these two commands print is
//! `eprintln!("xenon {cmd}: {e}")`, with no input-path text spliced in, so
//! a real file and the identical bytes over stdin must print exactly the
//! same line).
//!
//! debug-bundle/repro/timeline/schema are deliberately untested here: they
//! do not have stdin support (out of scope for this change -- their own
//! `FILE`/`BUNDLE` arguments still require a real path).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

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

/// Same per-test scratch-directory recipe every other `*_cli.rs` file in
/// this directory already uses (no `tempfile` crate; a new dependency
/// needs its own ARCH-REQ-9/18 intake note first).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xenon-cli-stdin-test-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// A real file-path invocation. `stdin` is explicitly `Stdio::null()`
/// (rather than left at the default inherited handle) so these
/// comparison runs can never accidentally block on -- or accidentally
/// succeed by reading -- this test process's own stdin.
fn run_xenon(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xenon"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("spawn the built xenon binary")
}

/// Same binary, same args, but `FILE`'s bytes arrive over a real OS pipe
/// on stdin instead of a named path -- `args` must contain `"-"` wherever
/// the command's own `FILE` argument goes. The write happens on a second
/// thread so a fixture larger than the OS pipe buffer could never
/// deadlock this test against the child's own stdout/stderr buffers
/// filling up first (not reachable with these small fixtures, but the
/// right shape regardless).
fn run_xenon_stdin(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xenon"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn the built xenon binary");
    let mut stdin = child.stdin.take().expect("child stdin handle");
    let owned_input = input.to_vec();
    let writer = std::thread::spawn(move || {
        stdin
            .write_all(&owned_input)
            .expect("write fixture bytes to child stdin");
        // `stdin` drops here, closing the write end -- the child's
        // `read_to_end` sees a real EOF, exactly as it would reading a
        // real file to its end.
    });
    let output = child.wait_with_output().expect("wait for child");
    writer.join().expect("stdin-writing thread panicked");
    output
}

fn exit_code(output: &Output) -> i32 {
    output.status.code().expect("process exited with a code")
}

// ---------------------------------------------------------------------
// Success path: FILE="-" over stdin must behave identically to the same
// bytes read from a real path, for each of the seven commands.
// ---------------------------------------------------------------------

#[test]
fn open_stdin_json_matches_open_file_json_byte_for_byte() {
    let fixture = corpus_fixture("three-slides.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");

    let file_run = run_xenon(&["open", "--json", fixture.to_str().expect("utf8 path")]);
    let stdin_run = run_xenon_stdin(&["open", "--json", "-"], &bytes);

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        stdin_run.stdout, file_run.stdout,
        "piping the same bytes via stdin (FILE=\"-\") must produce byte-identical --json \
         output to reading them from a real path"
    );
}

#[test]
fn inspect_stdin_json_matches_inspect_file_json_byte_for_byte() {
    let fixture = corpus_fixture("three-slides.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");

    let file_run = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
    let stdin_run = run_xenon_stdin(&["inspect", "--json", "-"], &bytes);

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        stdin_run.stdout, file_run.stdout,
        "piping the same bytes via stdin (FILE=\"-\") must produce byte-identical --json \
         output to reading them from a real path"
    );
}

#[test]
fn verify_stdin_json_matches_verify_file_json_byte_for_byte() {
    let fixture = corpus_fixture("three-slides.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");

    let file_run = run_xenon(&["verify", "--json", fixture.to_str().expect("utf8 path")]);
    let stdin_run = run_xenon_stdin(&["verify", "--json", "-"], &bytes);

    assert_eq!(
        exit_code(&file_run),
        exit_code(&stdin_run),
        "file stderr: {}\nstdin stderr: {}",
        String::from_utf8_lossy(&file_run.stderr),
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        stdin_run.stdout, file_run.stdout,
        "piping the same bytes via stdin (FILE=\"-\") must produce a byte-identical SPEC-06 \
         report to reading them from a real path"
    );
}

#[test]
fn render_stdin_output_matches_render_file_output_byte_for_byte() {
    let dir = scratch_dir("render");
    let fixture = corpus_fixture("ascii-text.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");
    let file_out = dir.join("file.png");
    let stdin_out = dir.join("stdin.png");

    let file_run = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "-o",
        file_out.to_str().expect("utf8 path"),
    ]);
    let stdin_run = run_xenon_stdin(
        &["render", "-", "-o", stdin_out.to_str().expect("utf8 path")],
        &bytes,
    );

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );

    let file_png = fs::read(&file_out).expect("read file-run PNG");
    let stdin_png = fs::read(&stdin_out).expect("read stdin-run PNG");
    assert_eq!(
        stdin_png, file_png,
        "rendering the same slide bytes via stdin must produce the identical PNG a \
         file-path render produces"
    );
    assert!(
        !file_png.is_empty(),
        "sanity: a real PNG was actually written"
    );
}

#[test]
fn thumbnails_stdin_output_matches_thumbnails_file_output_byte_for_byte() {
    let dir = scratch_dir("thumbnails");
    let fixture = corpus_fixture("minimal.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");
    let file_out = dir.join("file.png");
    let stdin_out = dir.join("stdin.png");

    let file_run = run_xenon(&[
        "thumbnails",
        fixture.to_str().expect("utf8 path"),
        "-o",
        file_out.to_str().expect("utf8 path"),
    ]);
    let stdin_run = run_xenon_stdin(
        &[
            "thumbnails",
            "-",
            "-o",
            stdin_out.to_str().expect("utf8 path"),
        ],
        &bytes,
    );

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );

    let file_png = fs::read(&file_out).expect("read file-run PNG");
    let stdin_png = fs::read(&stdin_out).expect("read stdin-run PNG");
    assert_eq!(
        stdin_png, file_png,
        "thumbnailing the same slide bytes via stdin must produce the identical PNG a \
         file-path thumbnail produces"
    );
    assert!(
        !file_png.is_empty(),
        "sanity: a real PNG was actually written"
    );
}

#[test]
fn serialize_stdin_matches_serialize_file_bytes_and_loss_report() {
    let dir = scratch_dir("serialize");
    let fixture = corpus_fixture("minimal.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");
    let file_out = dir.join("file.pptx");
    let stdin_out = dir.join("stdin.pptx");

    let file_run = run_xenon(&[
        "serialize",
        fixture.to_str().expect("utf8 path"),
        "-o",
        file_out.to_str().expect("utf8 path"),
        "--json",
    ]);
    let stdin_run = run_xenon_stdin(
        &[
            "serialize",
            "-",
            "-o",
            stdin_out.to_str().expect("utf8 path"),
            "--json",
        ],
        &bytes,
    );

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );

    let file_bytes = fs::read(&file_out).expect("read file-run output");
    let stdin_bytes = fs::read(&stdin_out).expect("read stdin-run output");
    assert_eq!(
        stdin_bytes, file_bytes,
        "serializing the same input bytes via stdin must write the identical -o bytes a \
         file-path serialize writes"
    );
    assert_eq!(
        stdin_run.stdout, file_run.stdout,
        "the engine's own loss-report JSON (--json; no filename embedded in it) must be \
         byte-identical between the stdin and file-path runs"
    );
}

#[test]
fn edit_stdin_matches_edit_file_bytes_and_result_json() {
    // The identical fixture/shape/hex `edit_cli.rs`'s own
    // `ONE_TITLE_SHAPE_HEX`/`set_run_text_txn` use, re-derived here rather
    // than shared across files (each `*_cli.rs` integration test file in
    // this directory is compiled as its own independent test binary, so
    // there is no `mod` to import from).
    const ONE_TITLE_SHAPE_HEX: &str = "5329802510274a490de252469825e827";
    fn set_run_text_txn(text: &str) -> String {
        format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{ONE_TITLE_SHAPE_HEX}:p0:r0","text":"{text}"}}}}]}}"#
        )
    }

    let dir = scratch_dir("edit");
    let fixture = corpus_fixture("one-title.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");
    let txn_json = set_run_text_txn("Stdin Rocks Too");
    let txn_path = dir.join("txn.json");
    fs::write(&txn_path, &txn_json).expect("write txn fixture");
    let file_out = dir.join("file.pptx");
    let stdin_out = dir.join("stdin.pptx");

    let file_run = run_xenon(&[
        "edit",
        fixture.to_str().expect("utf8 path"),
        "--txn",
        txn_path.to_str().expect("utf8 path"),
        "-o",
        file_out.to_str().expect("utf8 path"),
        "--json",
    ]);
    let stdin_run = run_xenon_stdin(
        &[
            "edit",
            "-",
            "--txn",
            txn_path.to_str().expect("utf8 path"),
            "-o",
            stdin_out.to_str().expect("utf8 path"),
            "--json",
        ],
        &bytes,
    );

    assert_eq!(
        exit_code(&file_run),
        0,
        "file run stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        0,
        "stdin run stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );

    let file_bytes = fs::read(&file_out).expect("read file-run output");
    let stdin_bytes = fs::read(&stdin_out).expect("read stdin-run output");
    assert_eq!(
        stdin_bytes, file_bytes,
        "applying the same transaction to the same input bytes via stdin must write the \
         identical -o bytes a file-path edit writes"
    );
    assert_eq!(
        stdin_run.stdout, file_run.stdout,
        "the engine's own apply_transaction result JSON must be byte-identical between the \
         stdin and file-path runs"
    );
    assert_ne!(
        stdin_bytes, bytes,
        "sanity: the edit must actually have changed the bytes"
    );
}

// ---------------------------------------------------------------------
// Error path: an empty/invalid stdin stream must fail with the SAME real
// error an empty/invalid on-disk file already does -- not a new ad hoc
// failure mode. `read_input_bytes` has no opinion on package validity in
// either branch; both feed whatever bytes they got to the identical
// downstream `Package::open`/engine call.
// ---------------------------------------------------------------------

#[test]
fn open_empty_stdin_matches_open_empty_file_same_real_error() {
    let dir = scratch_dir("open_empty");
    let empty_file = dir.join("empty.pptx");
    fs::write(&empty_file, b"").expect("write empty file");

    let file_run = run_xenon(&["open", empty_file.to_str().expect("utf8 path")]);
    let stdin_run = run_xenon_stdin(&["open", "-"], b"");

    assert_eq!(
        exit_code(&file_run),
        exit_code(&stdin_run),
        "an empty stdin stream must fail with the same exit code an empty on-disk file does \
         (file stderr: {}, stdin stderr: {})",
        String::from_utf8_lossy(&file_run.stderr),
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        2,
        "an empty package is a real Package::open engine failure (exit 2), not an I/O \
         failure reading stdin itself -- stdin stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        file_run.stderr, stdin_run.stderr,
        "`run_open`'s own error line (`eprintln!(\"xenon open: {{e}}\")`) never embeds the \
         input path, so an empty file and empty stdin must print byte-identical stderr \
         naming the identical E_* code"
    );
}

#[test]
fn verify_corrupt_stdin_matches_verify_corrupt_file_same_e_star_error() {
    let dir = scratch_dir("verify_corrupt");
    let corrupt_bytes: &[u8] = b"this is not a zip/opc container";
    let corrupt_file = dir.join("bogus.pptx");
    fs::write(&corrupt_file, corrupt_bytes).expect("write corrupt file");

    let file_run = run_xenon(&["verify", corrupt_file.to_str().expect("utf8 path")]);
    let stdin_run = run_xenon_stdin(&["verify", "-"], corrupt_bytes);

    assert_eq!(
        exit_code(&file_run),
        2,
        "file stderr: {}",
        String::from_utf8_lossy(&file_run.stderr)
    );
    assert_eq!(
        exit_code(&stdin_run),
        2,
        "stdin stderr: {}",
        String::from_utf8_lossy(&stdin_run.stderr)
    );
    assert_eq!(
        file_run.stderr, stdin_run.stderr,
        "`run_verify`'s own error line (`eprintln!(\"xenon verify: {{e}}\")`) never embeds \
         the input path either, so a corrupt file and the identical corrupt bytes over \
         stdin must print byte-identical stderr naming the same E_* code"
    );
    let stderr = String::from_utf8_lossy(&stdin_run.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {stderr:?}"
    );
}

// ---------------------------------------------------------------------
// A literal "-" must be recognized as the stdin sentinel, not rejected by
// the flag parser as an "unrecognized flag" -- every one of these
// commands' hand-rolled parsers has a generic `starts_with('-')` catch-all
// for unknown flags, and "-" itself starts with '-' too, so this is a
// real, easy-to-reintroduce ordering bug distinct from `read_input_bytes`
// itself.
// ---------------------------------------------------------------------

#[test]
fn a_bare_dash_file_argument_is_not_rejected_as_an_unrecognized_flag() {
    let fixture = corpus_fixture("minimal.pptx");
    let bytes = fs::read(&fixture).expect("read fixture");

    for cmd in ["open", "inspect", "verify"] {
        let output = run_xenon_stdin(&[cmd, "-"], &bytes);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("unrecognized flag"),
            "{cmd} -: a bare \"-\" FILE argument must be read as stdin, not rejected as an \
             unrecognized flag -- stderr: {stderr:?}"
        );
        assert_eq!(exit_code(&output), 0, "{cmd} -: stderr: {stderr}");
    }
}
