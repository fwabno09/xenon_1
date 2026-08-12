//! Integration tests for the actual, compiled `xenon` binary's
//! `thumbnails` subcommand (SPEC-11's own command-reference row, `xenon
//! thumbnails <file>` / `--px <n>` (default 256)) -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a real
//! invocation of the CLI produces" standard `render_cli.rs`'s own doc
//! comment already states, in a separate file so this run's edits stay
//! disjoint from the pre-existing ones.
//!
//! **What this file is actually for.** `xenon thumbnails` is a
//! pass-through over `xenon_core::engine::Engine::thumbnail_png`, which
//! owns SPEC-05 RN-REQ-8's whole thumbnail rule. So the properties worth
//! pinning at the CLI layer are not RN-REQ-8's arithmetic (already pinned
//! by `crates/xenon-core/tests/thumbnail_e2e.rs` against the engine
//! itself) but the three things only this layer can get wrong:
//!
//! 1. that `--px` actually reaches the engine's `opts_json` and drives the
//!    output's real decoded pixel size;
//! 2. that an ABSENT `--px` reaches the engine as "no option" -- i.e. that
//!    the default in force is the engine's, not a second copy of `256`
//!    living in the CLI;
//! 3. that SPEC-11's 1-based `--slide N` maps to API-REQ-4/5's 0-based
//!    engine index, checked against real `Engine::thumbnail_png` bytes
//!    rather than asserted in a comment.
//!
//! Plus the v1.9 exit-code matrix rows this command can reach.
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

/// Same per-test scratch-directory recipe `render_cli.rs`'s own
/// `scratch_dir` already uses (no `tempfile` crate; see that function's
/// doc comment for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("xenon-cli-thumbs-{name}-{}", std::process::id()));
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

/// Decodes a PNG file's `(width, height)` -- test-side verification only,
/// with the same pinned `png` crate and the same colour-type/bit-depth
/// assertions `render_cli.rs`'s own `decode_png_file` uses (they make the
/// buffer's stride unambiguous, so a size claim really is about pixels).
fn decode_png_size(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    (info.width, info.height)
}

/// The library-side reference: the exact bytes `Engine::thumbnail_png`
/// produces for a 0-BASED index, opened through the same API-REQ-28 blob
/// envelope the CLI itself uses.
fn engine_thumbnail(fixture: &Path, slide_0based: u32, opts_json: &str) -> Vec<u8> {
    let bytes = fs::read(fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open real fixture");
    engine
        .thumbnail_png(slide_0based, opts_json)
        .expect("engine thumbnail succeeds")
}

/// Property (1): `--px` is genuinely read, genuinely forwarded, and
/// genuinely drives the decoded longest edge. The expectations are not
/// re-derived here -- they are exactly the `(max_edge, expected)` pairs
/// `crates/xenon-core/tests/thumbnail_e2e.rs::
/// requested_max_edge_becomes_the_decoded_longest_edge` already pins
/// against the engine for this same 1280x720 fixture, so a divergence
/// means the CLI mangled the option, not that the rule changed.
#[test]
fn px_flag_drives_the_real_decoded_longest_edge() {
    let dir = scratch_dir("px_drives_longest_edge");
    let fixture = corpus_fixture("three-slides.pptx");

    for (px, expected) in [("100", (100u32, 56u32)), ("64", (64, 36))] {
        let out = dir.join(format!("t{px}.png"));
        let output = run_xenon(&[
            "thumbnails",
            fixture.to_str().expect("utf8 path"),
            "--px",
            px,
            "-o",
            out.to_str().expect("utf8 path"),
        ]);
        assert_eq!(
            exit_code(&output),
            0,
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let got = decode_png_size(&out);
        assert_eq!(got, expected, "--px {px} must produce {expected:?}");
    }
}

/// Property (2), the one that keeps CLI-INV-1 honest: with NO `--px`, the
/// CLI must send the engine the empty options object, so the engine's own
/// `DEFAULT_THUMBNAIL_MAX_EDGE_PX` is what applies. Asserted as byte
/// equality against `Engine::thumbnail_png(0, "{}")` -- if this file ever
/// grew its own `256` literal and spelled it into `opts_json`, the bytes
/// would still match today but the test below (which pins the *decoded*
/// size to 256 too) plus this equality together make the pass-through the
/// simplest way to stay green.
#[test]
fn absent_px_defers_to_the_engines_own_default() {
    let dir = scratch_dir("absent_px_defers_to_engine");
    let out = dir.join("default.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "thumbnails",
        fixture.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let via_cli = fs::read(&out).expect("read CLI output PNG");
    let via_lib = engine_thumbnail(&fixture, 0, "{}");
    assert_eq!(
        via_cli, via_lib,
        "no --px must be byte-identical to Engine::thumbnail_png(0, \"{{}}\")"
    );
    assert_eq!(
        decode_png_size(&out),
        (256, 144),
        "SPEC-05's 256-px default longest edge must be what actually came out"
    );
}

/// Property (3), the index-convention pin the task asks for as a test
/// rather than a comment: SPEC-11's `--slide N` is 1-based, API-REQ-4/5
/// freezes the Engine at 0-based, so `--slide N` must address engine
/// index `N - 1`.
///
/// **Why this is pinned at the range boundary and not by comparing
/// pixels.** The obvious test -- "`--slide 2`'s bytes equal
/// `Engine::thumbnail_png(1, ..)`'s bytes" -- proves nothing on the
/// fixtures this repo actually ships. Measured this run with the built
/// binary: all three slides of `corpus/00_smoke/three-slides.pptx` render
/// to the *same* PNG (`md5 40dd0701b3e9e36e5d8fd144436d82db` for
/// `--slide 1|2|3` alike at the default thumbnail size, and
/// `ccefd71fa5b76f7a41ccfac0fae0910c` for all three at full `render`
/// scale). A byte-equality assertion against any index in `0..3` would
/// pass no matter which index the CLI actually passed, so it would be
/// decoration.
///
/// The range boundary *is* observable on that fixture, and it moves under
/// exactly the mutation this test exists to catch:
///
/// - deck has 3 slides, so `--slide 3` must SUCCEED (engine index 2) --
///   drop the `- 1` and index 3 is out of range, so this line fails;
/// - `--slide 4` must FAIL with `E_RANGE`, and the CLI's own annotation
///   must name engine index **3** -- the conversion arithmetic printed in
///   full, so an off-by-one changes the asserted digit.
///
/// (Noted while writing this: the pre-existing
/// `render_cli.rs::render_selects_a_specific_slide_by_1_based_index` is
/// byte-equality-only against this same all-identical fixture, so it has
/// the weakness described above. Left alone -- it is not this run's file
/// and it is not wrong, only weaker than it reads.)
#[test]
fn slide_n_addresses_engine_index_n_minus_1_pinned_at_the_range_boundary() {
    let dir = scratch_dir("slide_n_is_engine_n_minus_1");
    let fixture = corpus_fixture("three-slides.pptx");
    let path = fixture.to_str().expect("utf8 path");

    // Precondition, established from the engine rather than assumed: this
    // deck really does have 3 slides, so 3 is the last valid 1-based index.
    let bytes = fs::read(&fixture).expect("read fixture bytes");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let engine = Engine::open(&blobs, "{}").expect("open real fixture");
    assert_eq!(
        engine.slide_count(),
        3,
        "this test's boundary numbers are derived from the deck's real slide count"
    );

    let last = dir.join("last.png");
    let output = run_xenon(&[
        "thumbnails",
        path,
        "--slide",
        "3",
        "-o",
        last.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "--slide 3 is the LAST valid 1-based index on a 3-slide deck and must \
         succeed (it is engine index 2); stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let past = dir.join("past.png");
    let output = run_xenon(&[
        "thumbnails",
        path,
        "--slide",
        "4",
        "-o",
        past.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        2,
        "--slide 4 is one past the end and must be the engine's E_RANGE"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("index 3"),
        "the engine must have been asked for index 4-1 == 3, and the CLI must \
         say so; got: {stderr:?}"
    );
    assert!(!past.exists());
}

/// The same conversion from the other end: the CLI's default (no
/// `--slide`) is SPEC-11's slide 1, which is engine index 0. Byte
/// equality is weak evidence of *which* slide on this all-identical
/// fixture (see the boundary test above), but it is strong evidence that
/// the default and the explicit `--slide 1` take the same path and that
/// neither underflows -- a `- 2` conversion panics on `--slide 1` in a
/// debug build and cannot reach exit 0 here.
#[test]
fn default_slide_is_1_based_slide_1_i_e_engine_index_0() {
    let dir = scratch_dir("default_slide_is_engine_0");
    let fixture = corpus_fixture("three-slides.pptx");
    let implicit = dir.join("implicit.png");
    let explicit = dir.join("explicit.png");

    for (out, args) in [
        (&implicit, vec![]),
        (&explicit, vec!["--slide".to_string(), "1".to_string()]),
    ] {
        let mut argv: Vec<String> = vec![
            "thumbnails".to_string(),
            fixture.to_str().expect("utf8 path").to_string(),
        ];
        argv.extend(args);
        argv.push("-o".to_string());
        argv.push(out.to_str().expect("utf8 path").to_string());
        let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
        let output = run_xenon(&borrowed);
        assert_eq!(
            exit_code(&output),
            0,
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let via_lib = engine_thumbnail(&fixture, 0, "{}");
    assert_eq!(
        fs::read(&implicit).expect("read implicit"),
        via_lib,
        "no --slide must mean engine index 0"
    );
    assert_eq!(
        fs::read(&explicit).expect("read explicit"),
        via_lib,
        "--slide 1 must mean engine index 0"
    );
}

/// v1.9 exit-code matrix, slot 3 ("usage error; argument parsing only"):
/// `--slide 0` names no slide in any deck and would underflow the 1-based
/// -> 0-based conversion, so the CLI rejects it before any engine call.
#[test]
fn slide_zero_is_a_usage_error_not_an_engine_error() {
    let dir = scratch_dir("slide_zero_is_usage");
    let out = dir.join("never.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "thumbnails",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "0",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("1-based"),
        "stderr must explain the index convention, got: {stderr:?}"
    );
    assert!(
        !out.exists(),
        "a usage error must not have produced an output file"
    );
}

/// v1.9 exit-code matrix, slot 2 ("operation failed"): an in-grammar
/// `--slide N` past the end of this deck is a fact about the DECK, so the
/// engine's own `E_RANGE` reaches stderr by name. The second assertion is
/// the user-facing half of the index conversion: `E_RANGE`'s message is
/// authored in the engine's 0-based space (it says "98" for `--slide 99`),
/// so the CLI annotates it with the mapping rather than leaving the user
/// to guess why the number moved.
#[test]
fn slide_past_the_end_is_e_range_annotated_with_the_index_mapping() {
    let dir = scratch_dir("slide_past_end_is_e_range");
    let out = dir.join("never.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "thumbnails",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "99",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 2);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_RANGE"),
        "CLI-REQ-2: an exit-2 failure names its E_* code, got: {stderr:?}"
    );
    assert!(
        stderr.contains("--slide 99 is 1-based") && stderr.contains("index 98"),
        "the 1-based -> 0-based mapping must be spelled out, got: {stderr:?}"
    );
    assert!(!out.exists(), "a failed thumbnail must write no file");
}

/// SPEC-05 RN-REQ-8's "`max_edge` <= 0 is `E_INVALID_ARG`" is the
/// ENGINE's rule, and this test is what proves the CLI did not quietly
/// grow its own copy of it: the refusal that reaches stderr is the
/// engine's, word for word (`E_INVALID_ARG (thumbnail_png): max_edge must
/// be a positive pixel count (SPEC-05 RN-REQ-8), got 0`), and it maps to
/// the matrix's usage slot because the rejected value is one the user
/// typed.
#[test]
fn px_zero_is_refused_by_the_engine_and_reported_as_a_usage_error() {
    let dir = scratch_dir("px_zero_refused_by_engine");
    let out = dir.join("never.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "thumbnails",
        fixture.to_str().expect("utf8 path"),
        "--px",
        "0",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_INVALID_ARG") && stderr.contains("thumbnail_png"),
        "the engine's own typed refusal must be what the user sees, got: {stderr:?}"
    );
    assert!(
        stderr.contains("RN-REQ-8"),
        "the engine's message cites the requirement by ID; the CLI must not \
         have replaced it with its own wording, got: {stderr:?}"
    );
    assert!(!out.exists());
}

/// v1.9 exit-code matrix, slot 4 ("I/O error outside the engine"): the
/// input file itself could not be read, so the engine never looked at it.
#[test]
fn missing_input_file_is_an_io_error() {
    let dir = scratch_dir("missing_input_is_io");
    let out = dir.join("never.png");
    let missing = dir.join("no-such-deck.pptx");

    let output = run_xenon(&[
        "thumbnails",
        missing.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 4);
    assert!(!out.exists());
}
