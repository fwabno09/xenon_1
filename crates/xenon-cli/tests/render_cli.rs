//! Integration tests for the actual, compiled `xenon` binary (SPEC-11's
//! first real command, `xenon render`) -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, not by calling library functions
//! directly, so these exercise exactly what a real invocation of the CLI
//! produces: real stdout/stderr text, real process exit codes, and a real
//! PNG file on disk decoded back and checked for genuine non-blank pixel
//! content (the same "actual CLI entry point, real pixel evidence"
//! standard `xenon-core::tests::render_e2e` already holds itself to).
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

/// A fresh, per-test scratch directory under the OS temp dir -- no
/// `tempfile` crate (a new dependency needs its own ARCH-REQ-9/18 intake
/// note first); `name` must be unique per call site so parallel `cargo
/// test` threads never collide, and `process::id()` keeps repeated local
/// runs from tripping over a previous run's leftovers.
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xenon-cli-test-{name}-{}", std::process::id()));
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

/// Decodes a PNG file's `(width, height, rgba8_pixels)` -- test-side
/// verification only (the engine itself never decodes PNGs it produces),
/// same helper shape and same pinned `png` crate `xenon-core`'s own
/// `render_e2e.rs` already uses for this.
fn decode_png_file(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn all_pixels_white(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4).all(|p| p == [255, 255, 255, 255])
}

#[test]
fn render_writes_a_real_non_blank_png_for_a_real_fixture() {
    let dir = scratch_dir("render_writes_a_real_non_blank_png");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");

    let output = run_xenon(&[
        "render",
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
    assert!(out.exists(), "the CLI must have written {}", out.display());

    let (w, h, pixels) = decode_png_file(&out);
    assert!(w > 0 && h > 0, "decoded a real canvas, got {w}x{h}");
    assert!(
        !all_pixels_white(&pixels),
        "ascii-text.pptx's one textbox should paint something, not a blank canvas"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("rendered") && stdout.contains("bytes"),
        "stdout should report what was rendered, got: {stdout:?}"
    );
}

#[test]
fn render_defaults_to_slide_1_matching_render_slide_by_index() {
    let dir = scratch_dir("render_defaults_to_slide_1");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 0);

    let via_cli = fs::read(&out).expect("read CLI output PNG");
    let bytes = fs::read(&fixture).expect("read fixture bytes");
    let via_lib =
        xenon_core::render::render_slide_by_index(&bytes, None, None, None).expect("library call");
    assert_eq!(
        via_cli, via_lib,
        "the CLI's default (no --slide) must match the library default exactly"
    );
}

#[test]
fn render_selects_a_specific_slide_by_1_based_index() {
    let dir = scratch_dir("render_selects_a_specific_slide");
    let out2 = dir.join("slide2.png");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "2",
        "-o",
        out2.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let via_cli = fs::read(&out2).expect("read CLI output PNG");
    let bytes = fs::read(&fixture).expect("read fixture bytes");
    let via_lib = xenon_core::render::render_slide_by_index(&bytes, Some(2), None, None)
        .expect("library call for slide 2");
    assert_eq!(via_cli, via_lib, "--slide 2 must select the same part");
}

#[test]
fn render_accepts_a_scale_flag_and_actually_scales_the_output() {
    let dir = scratch_dir("render_accepts_a_scale_flag");
    let base_out = dir.join("base.png");
    let scaled_out = dir.join("scaled.png");
    let fixture = corpus_fixture("ascii-text.pptx");
    let fixture_str = fixture.to_str().expect("utf8 path");

    let base = run_xenon(&["render", fixture_str, "-o", base_out.to_str().unwrap()]);
    assert_eq!(exit_code(&base), 0);
    let scaled = run_xenon(&[
        "render",
        fixture_str,
        "--scale",
        "2.0",
        "-o",
        scaled_out.to_str().unwrap(),
    ]);
    assert_eq!(
        exit_code(&scaled),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&scaled.stderr)
    );

    let (base_w, base_h, _) = decode_png_file(&base_out);
    let (scaled_w, scaled_h, _) = decode_png_file(&scaled_out);
    assert_eq!(scaled_w, base_w * 2, "--scale 2.0 must double pixel width");
    assert_eq!(scaled_h, base_h * 2, "--scale 2.0 must double pixel height");
}

// ---------------------------------------------------------------------
// `--format png|jpeg` (dep-intake-010-jpeg-encoder.md /
// media-intake-003-jpeg-raster-encode.md): defaults to `png` -- every
// invocation above this section never passes `--format` at all and must
// keep behaving exactly as it did before this flag existed.
// ---------------------------------------------------------------------

/// Decodes a JPEG file's `(width, height, rgba8_pixels)` -- test-side
/// verification only, same posture as [`decode_png_file`] above, reusing
/// the already-pinned intake-008 `zune-jpeg` crate (a genuinely different
/// crate from `jpeg-encoder`, the one the actual binary encodes with --
/// real cross-implementation verification, not the same crate checking
/// its own output the way [`decode_png_file`] necessarily does for PNG).
fn decode_jpeg_file(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // One decoder instance, `decode_headers` then `decode` -- the exact
    // proven call sequence `xenon_raster::image::decode_jpeg` already
    // establishes (that function's own `Option`/pixel-budget-checking
    // wrapper isn't needed here, just its real call order).
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&bytes));
    decoder.decode_headers().expect("headers decode");
    let info = decoder.info().expect("info available");
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    let rgb = decoder.decode().expect("full decode");
    let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
    for px in rgb.chunks_exact(3) {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    (width, height, rgba)
}

#[test]
fn render_accepts_a_format_flag_and_writes_a_real_jpeg() {
    let dir = scratch_dir("render_accepts_a_format_flag");
    let out = dir.join("out.jpeg");
    let fixture = corpus_fixture("ascii-text.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--format",
        "jpeg",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out.exists(), "the CLI must have written {}", out.display());

    let bytes = fs::read(&out).expect("read the written file");
    assert_eq!(&bytes[0..2], &[0xFF, 0xD8], "JPEG SOI marker");
    assert_eq!(&bytes[bytes.len() - 2..], [0xFF, 0xD9], "JPEG EOI marker");

    let (w, h, pixels) = decode_jpeg_file(&out);
    assert!(w > 0 && h > 0, "decoded a real canvas, got {w}x{h}");
    assert!(
        pixels
            .chunks_exact(4)
            .any(|p| p[0].abs_diff(255) > 20 || p[1].abs_diff(255) > 20 || p[2].abs_diff(255) > 20),
        "ascii-text.pptx's one textbox should still paint something after \
         lossy JPEG encoding, not just compression noise"
    );
}

#[test]
fn render_format_png_is_the_default_and_matches_an_explicit_format_png() {
    let dir = scratch_dir("render_format_png_is_the_default");
    let default_out = dir.join("default.png");
    let explicit_out = dir.join("explicit.png");
    let fixture = corpus_fixture("ascii-text.pptx");
    let fixture_str = fixture.to_str().expect("utf8 path");

    let default_run = run_xenon(&["render", fixture_str, "-o", default_out.to_str().unwrap()]);
    assert_eq!(exit_code(&default_run), 0);
    let explicit_run = run_xenon(&[
        "render",
        fixture_str,
        "--format",
        "png",
        "-o",
        explicit_out.to_str().unwrap(),
    ]);
    assert_eq!(exit_code(&explicit_run), 0);

    let default_bytes = fs::read(&default_out).expect("read default output");
    let explicit_bytes = fs::read(&explicit_out).expect("read explicit --format png output");
    assert_eq!(
        default_bytes, explicit_bytes,
        "omitting --format must be byte-identical to passing --format png explicitly"
    );
    assert_eq!(
        &default_bytes[0..8],
        b"\x89PNG\r\n\x1a\n",
        "still PNG by default"
    );
}

#[test]
fn render_invalid_format_is_a_usage_error_exit_3() {
    let dir = scratch_dir("render_invalid_format");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");
    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--format",
        "bmp",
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
        !out.exists(),
        "no output file should be written on a usage error"
    );
}

#[test]
fn render_missing_out_flag_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("ascii-text.pptx");
    let output = run_xenon(&["render", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 3);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("-o/--out"),
        "usage message should name the missing flag"
    );
}

#[test]
fn render_missing_file_argument_is_a_usage_error_exit_3() {
    let dir = scratch_dir("render_missing_file_argument");
    let out = dir.join("out.png");
    let output = run_xenon(&["render", "-o", out.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn render_invalid_scale_is_a_usage_error_exit_3() {
    let dir = scratch_dir("render_invalid_scale");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");
    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--scale",
        "not-a-number",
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
        !out.exists(),
        "no output file should be written on a usage error"
    );
}

#[test]
fn render_nonexistent_input_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("render_nonexistent_input_file");
    let missing = dir.join("does-not-exist.pptx");
    let out = dir.join("out.png");
    let output = run_xenon(&[
        "render",
        missing.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        4,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn render_corrupt_package_is_an_operation_error_exit_2() {
    let dir = scratch_dir("render_corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");
    let out = dir.join("out.png");

    let output = run_xenon(&[
        "render",
        bogus.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !out.exists(),
        "no output file should be written on an operation error"
    );
}

#[test]
fn render_out_of_range_slide_is_an_operation_error_exit_2() {
    let dir = scratch_dir("render_out_of_range_slide");
    let fixture = corpus_fixture("three-slides.pptx");
    let out = dir.join("out.png");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--slide",
        "999",
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("999") && stderr.contains("3"),
        "error should name both the requested index and the available count, got: {stderr:?}"
    );
}

// ---------------------------------------------------------------------
// `xenon render --all` (SPEC-11 batch mode). The continue-vs-fail-fast
// per-slide semantic lives in xenon-core::render::render_all_slides and
// is tested thoroughly there (xenon-core::tests::render_e2e) with a
// hand-built corrupted-slide fixture -- xenon-cli's own dev-dependencies
// are ARCH-REQ-1-constrained to xenon-core only, so this crate's own
// tests exercise the CLI wiring (flag parsing, file naming, exit codes)
// against real, always-available fixtures instead of duplicating that
// lower-level fixture-corruption machinery here.
// ---------------------------------------------------------------------

#[test]
fn render_all_writes_one_numbered_png_per_slide() {
    let dir = scratch_dir("render_all_writes_one_numbered_png_per_slide");
    let out_dir = dir.join("out");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--all",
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
            "expected {} to exist after --all",
            png_path.display()
        );
        let (w, h, _pixels) = decode_png_file(&png_path);
        assert!(
            w > 0 && h > 0,
            "slide {n}: a real decoded canvas, got {w}x{h}"
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("3 rendered, 0 failed"),
        "stdout should summarize the batch, got: {stdout:?}"
    );
}

/// `--all`'s own per-slide file extension follows `--format`: `slideNNN.
/// jpeg`, not `slideNNN.png`, when `--format jpeg` is given -- and no
/// `.png` file appears at all (the extension genuinely tracks the
/// selected format, not just an additional file alongside the PNG one).
#[test]
fn render_all_with_jpeg_format_writes_one_numbered_jpeg_per_slide() {
    let dir = scratch_dir("render_all_with_jpeg_format");
    let out_dir = dir.join("out");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--all",
        "--format",
        "jpeg",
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
        let jpeg_path = out_dir.join(format!("slide{n:03}.jpeg"));
        assert!(
            jpeg_path.exists(),
            "expected {} to exist after --all --format jpeg",
            jpeg_path.display()
        );
        assert!(
            !out_dir.join(format!("slide{n:03}.png")).exists(),
            "slide {n}: no .png file should exist when --format jpeg was requested"
        );
        let (w, h, _pixels) = decode_jpeg_file(&jpeg_path);
        assert!(
            w > 0 && h > 0,
            "slide {n}: a real decoded JPEG canvas, got {w}x{h}"
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("3 rendered, 0 failed"),
        "stdout should summarize the batch, got: {stdout:?}"
    );
}

#[test]
fn render_all_and_slide_together_is_a_usage_error_exit_3() {
    let dir = scratch_dir("render_all_and_slide_together");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--all",
        "--slide",
        "1",
        "-o",
        dir.join("out").to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("mutually exclusive"));
}

#[test]
fn render_fail_fast_without_all_is_a_usage_error_exit_3() {
    let dir = scratch_dir("render_fail_fast_without_all");
    let fixture = corpus_fixture("three-slides.pptx");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "--fail-fast",
        "-o",
        dir.join("out.png").to_str().expect("utf8 path"),
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("--fail-fast"));
}

#[test]
fn version_command_prints_the_crate_version_and_exits_0() {
    let output = run_xenon(&["version"]);
    assert_eq!(exit_code(&output), 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "version output should contain the crate version, got: {stdout:?}"
    );
}

#[test]
fn no_command_is_a_usage_error_exit_3() {
    let output = run_xenon(&[]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn unknown_command_is_a_usage_error_exit_3() {
    let output = run_xenon(&["frobnicate"]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("frobnicate"));
}
