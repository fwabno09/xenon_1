//! Integration tests for `xenon render`'s `--thumb-edge PX` flag (SPEC-11's
//! own `[--scale S | --thumb-edge PX]` citation, now wired -- see
//! `crates/xenon-cli/src/main.rs`'s own doc comment and
//! `xenon_core::engine::resolve_thumb_edge_scale`). Kept in its own file,
//! same reason `thumbnails_cli.rs`'s own doc comment gives for splitting
//! from `render_cli.rs`: this run's edits stay disjoint from the
//! pre-existing render test file.
//!
//! Run through `env!("CARGO_BIN_EXE_xenon")`, the same real-binary,
//! real-exit-code, real-decoded-PNG standard every other file in this
//! directory holds itself to.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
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

/// Same per-test scratch-directory recipe `render_cli.rs`'s own
/// `scratch_dir` uses (no `tempfile` crate; see that function's doc
/// comment for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xenon-cli-thumb-edge-{name}-{}",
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

/// Decodes a PNG file's `(width, height)` -- same pinned `png` crate and
/// colour-type/bit-depth assertions `render_cli.rs`'s own `decode_png_file`
/// and `thumbnails_cli.rs`'s own `decode_png_size` already use.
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

/// `three-slides.pptx` is a default-16:9 (12_192_000 x 6_858_000 EMU) deck,
/// which renders at `--scale 1.0` to exactly 1280x720 (`EMU_PER_PX_AT_SCALE_1
/// == 9525`, and both dimensions divide evenly by it). `--scale 0.5` and
/// `--thumb-edge 640` are therefore an EXACT pair on this fixture -- 640 is
/// precisely half of the longest edge (1280), so `thumbnail_scale_fx`
/// resolves `--thumb-edge 640` to scale_fx for exactly `0.5` with no
/// rounding remainder either flag's path could diverge on. This is the
/// real "render the same fixture once via --scale and once via an
/// equivalent --thumb-edge value, assert dimensions match" test.
#[test]
fn thumb_edge_and_equivalent_scale_produce_identical_png_dimensions() {
    let dir = scratch_dir("equivalent_dimensions");
    let via_scale = dir.join("via_scale.png");
    let via_edge = dir.join("via_edge.png");
    let fixture = corpus_fixture("three-slides.pptx");
    let fixture_str = fixture.to_str().expect("utf8 path");

    let scale_run = run_xenon(&[
        "render",
        fixture_str,
        "--scale",
        "0.5",
        "-o",
        via_scale.to_str().unwrap(),
    ]);
    assert_eq!(
        exit_code(&scale_run),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&scale_run.stderr)
    );

    let edge_run = run_xenon(&[
        "render",
        fixture_str,
        "--thumb-edge",
        "640",
        "-o",
        via_edge.to_str().unwrap(),
    ]);
    assert_eq!(
        exit_code(&edge_run),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&edge_run.stderr)
    );

    let scale_size = decode_png_size(&via_scale);
    let edge_size = decode_png_size(&via_edge);
    assert_eq!(
        scale_size, edge_size,
        "--scale 0.5 and --thumb-edge 640 must produce the same decoded PNG \
         dimensions on this 1280x720-native fixture"
    );
    assert_eq!(
        scale_size,
        (640, 360),
        "sanity: the shared dimensions must actually be the expected half-size, \
         not two flags agreeing on the wrong number"
    );
}

/// The mutual-exclusion rejection itself: SPEC-11 names `--scale` and
/// `--thumb-edge` as mutually exclusive, and `parse_render_args` must
/// reject both being present as a real usage error (exit 3) -- the exact
/// rejection shape `render_all_and_slide_together_is_a_usage_error_exit_3`
/// in `render_cli.rs` already establishes for `--all`/`--slide`: exit 3,
/// stderr names it "mutually exclusive", no output file written.
#[test]
fn scale_and_thumb_edge_together_is_a_usage_error_exit_3() {
    let dir = scratch_dir("scale_and_thumb_edge_together");
    let out = dir.join("never.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--scale",
        "0.5",
        "--thumb-edge",
        "640",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        3,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("mutually exclusive"),
        "stderr must name the two flags as mutually exclusive, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !out.exists(),
        "no output file should be written on a usage error"
    );
}

/// `--thumb-edge 0` names no valid pixel target (SPEC-05 RN-REQ-8's "PX <=
/// 0" rule, the same rule `thumbnails_cli.rs`'s own
/// `px_zero_is_refused_by_the_engine_and_reported_as_a_usage_error` pins
/// for `--px`) and must be rejected before any render is attempted.
#[test]
fn thumb_edge_zero_is_a_usage_error_exit_3() {
    let dir = scratch_dir("thumb_edge_zero");
    let out = dir.join("never.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--thumb-edge",
        "0",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        3,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!out.exists());
}

/// `--thumb-edge` also drives `--all` batch mode, resolved once up front
/// before the per-slide dispatch loop runs (see `run_render_dispatch`'s own
/// comment on this in `crates/xenon-cli/src/main.rs`).
#[test]
fn thumb_edge_drives_all_slides_in_batch_mode() {
    let dir = scratch_dir("thumb_edge_all");
    let out_dir = dir.join("out");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--all",
        "--thumb-edge",
        "640",
        "-o",
        out_dir.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for n in 1..=3 {
        let png_path = out_dir.join(format!("slide{n:03}.png"));
        assert!(
            png_path.exists(),
            "expected {} to exist",
            png_path.display()
        );
        assert_eq!(
            decode_png_size(&png_path),
            (640, 360),
            "slide {n}: --thumb-edge 640 must apply to every slide in --all mode"
        );
    }
}
