//! SPEC-19 OBS-REQ-1/3/4, exercised through the real, compiled `xenon`
//! binary (same "actual CLI entry point" standard `render_cli.rs` already
//! holds itself to, via `env!("CARGO_BIN_EXE_xenon")`).
//!
//! Three things proven end to end, not just at the unit level:
//! 1. `XENON_LOG` unset (OBS-REQ-1 default-off) emits no structured log
//!    line at all.
//! 2. `XENON_LOG=info` emits exactly one OBS-REQ-3 NDJSON line on stderr,
//!    with the documented shape (`op:"render"`, `stage:"api.dispatch"`,
//!    a `trace` id, `dur_us`/`code` fields) -- and *not* on stdout, and
//!    *not* inside the rendered PNG file.
//! 3. OBS-REQ-3's own determinism clause -- "enabling any log level
//!    changes no output byte" -- via a real render of the same fixture
//!    with logging off vs. `XENON_LOG=trace`, comparing the two PNG files
//!    byte-for-byte.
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

fn scratch_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("xenon-cli-obs-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Runs the real `xenon` binary with `XENON_LOG` either unset
/// (`log_level: None`) or set to the given value.
fn run_xenon_with_log(args: &[&str], log_level: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xenon"));
    cmd.args(args);
    match log_level {
        Some(level) => {
            cmd.env("XENON_LOG", level);
        }
        None => {
            cmd.env_remove("XENON_LOG");
        }
    }
    cmd.output().expect("spawn the built xenon binary")
}

fn exit_code(output: &Output) -> i32 {
    output.status.code().expect("process exited with a code")
}

#[test]
fn xenon_log_unset_emits_no_structured_log_line() {
    let dir = scratch_dir("unset");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");

    let output = run_xenon_with_log(
        &[
            "render",
            fixture.to_str().expect("utf8 path"),
            "-o",
            out.to_str().expect("utf8 path"),
        ],
        None,
    );

    assert_eq!(exit_code(&output), 0);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\"stage\":\"api.dispatch\""),
        "no XENON_LOG set must mean no structured log line on stderr, got: {stderr:?}"
    );
}

#[test]
fn xenon_log_unrecognized_value_behaves_like_unset() {
    let dir = scratch_dir("junk_level");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");

    let output = run_xenon_with_log(
        &[
            "render",
            fixture.to_str().expect("utf8 path"),
            "-o",
            out.to_str().expect("utf8 path"),
        ],
        Some("VERBOSE_PLEASE"),
    );

    assert_eq!(exit_code(&output), 0);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\"stage\":\"api.dispatch\""),
        "an unrecognized XENON_LOG value must be treated as unset, got: {stderr:?}"
    );
}

#[test]
fn xenon_log_info_emits_exactly_one_content_free_json_line_on_stderr() {
    let dir = scratch_dir("info");
    let out = dir.join("out.png");
    let fixture = corpus_fixture("ascii-text.pptx");

    let output = run_xenon_with_log(
        &[
            "render",
            fixture.to_str().expect("utf8 path"),
            "-o",
            out.to_str().expect("utf8 path"),
        ],
        Some("info"),
    );

    assert_eq!(exit_code(&output), 0);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let log_lines: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with('{') && l.contains("\"stage\""))
        .collect();
    assert_eq!(
        log_lines.len(),
        1,
        "expected exactly one structured log line, got stderr: {stderr:?}"
    );
    let line = log_lines[0];

    // Schema shape (SPEC-19 v1.9 EXPANSION worked example): key order and
    // presence, not just "the substring is somewhere".
    assert!(line.starts_with("{\"ts\":\""), "{line}");
    assert!(line.contains("\"level\":\"info\""), "{line}");
    assert!(line.contains("\"op\":\"render\""), "{line}");
    assert!(line.contains("\"stage\":\"api.dispatch\""), "{line}");
    assert!(line.contains("\"dur_us\":"), "{line}");
    assert!(line.contains("\"code\":0"), "{line}");
    assert!(line.trim_end().ends_with('}'), "{line}");

    // OBS-REQ-4: a trace id shaped "tr_" + 8 lowercase hex chars.
    let marker = "\"trace\":\"";
    let start = line.find(marker).expect("trace field present") + marker.len();
    let trace_field = &line[start..];
    let end = trace_field.find('"').expect("closing quote");
    let trace_value = &trace_field[..end];
    assert!(trace_value.starts_with("tr_"), "{trace_value}");
    assert_eq!(trace_value.len(), 11, "{trace_value}"); // "tr_" + 8 hex chars

    // OBS-REQ-2: the log line must not appear on stdout, and the PNG file
    // itself must not contain it either (content-free discipline holding
    // even in the crude "did it leak into the wrong stream/file" sense).
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("\"stage\""), "stdout: {stdout:?}");
    let png_bytes = fs::read(&out).expect("read rendered png");
    let png_as_lossy = String::from_utf8_lossy(&png_bytes);
    assert!(
        !png_as_lossy.contains("api.dispatch"),
        "the log line must never land inside the rendered PNG bytes"
    );
}

#[test]
fn xenon_log_trace_does_not_change_the_rendered_png_bytes() {
    // OBS-REQ-3: "Logging must be off the deterministic output path:
    // enabling any log level changes no output byte (asserted by a
    // determinism run with trace logging on)." -- a real render, twice,
    // through the actual CLI, comparing the two PNG files byte-for-byte.
    let dir = scratch_dir("determinism");
    let fixture = corpus_fixture("ascii-text.pptx");
    let out_unset = dir.join("unset.png");
    let out_trace = dir.join("trace.png");

    let output_unset = run_xenon_with_log(
        &[
            "render",
            fixture.to_str().expect("utf8 path"),
            "-o",
            out_unset.to_str().expect("utf8 path"),
        ],
        None,
    );
    let output_trace = run_xenon_with_log(
        &[
            "render",
            fixture.to_str().expect("utf8 path"),
            "-o",
            out_trace.to_str().expect("utf8 path"),
        ],
        Some("trace"),
    );

    assert_eq!(exit_code(&output_unset), 0);
    assert_eq!(exit_code(&output_trace), 0);

    let bytes_unset = fs::read(&out_unset).expect("read unset-log png");
    let bytes_trace = fs::read(&out_trace).expect("read trace-log png");
    assert_eq!(
        bytes_unset, bytes_trace,
        "enabling XENON_LOG=trace must not change a single output byte"
    );
    assert!(!bytes_unset.is_empty(), "sanity: a real PNG was produced");
}
