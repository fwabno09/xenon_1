//! Integration tests for the actual, compiled `xenon` binary's `verify`
//! subcommand (SPEC-11's own command reference row) -- run through
//! `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a real
//! invocation of the CLI produces" standard `open_cli.rs`/`inspect_cli.rs`
//! already follow, in a separate file so this run's edits stay disjoint
//! from those pre-existing files.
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
        "xenon-cli-verify-test-{name}-{}",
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

#[test]
fn verify_real_clean_fixture_is_exit_0_and_reports_zero_findings_in_human_mode() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["verify", fixture.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("3 slide(s)"),
        "expected the real 3-slide count, got: {stdout:?}"
    );
    assert!(stdout.contains("0 error(s)"), "got: {stdout:?}");
    assert!(stdout.contains("0 skipped detector(s)"), "got: {stdout:?}");
}

#[test]
fn verify_json_emits_the_real_engine_report_schema_verbatim() {
    let fixture = corpus_fixture("ascii-text.pptx");
    let output = run_xenon(&["verify", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: --json stdout must carry exactly one document, got: {stdout:?}"
    );
    let doc = lines[0];
    // This is the real xenon-verify Report schema, not a CLI-private
    // shape (see crates/xenon-cli/src/main.rs's own doc comment) -- the
    // envelope's own field order is asserted, not just field presence.
    assert!(
        doc.starts_with(r#"{"report_version":"0.1","engine":""#),
        "got: {doc}"
    );
    assert!(doc.contains(r#""slide_count":1"#), "{doc}");
    assert!(doc.contains(r#""errors":0"#), "{doc}");
    assert!(doc.contains(r#""diagnostics":[]"#), "{doc}");
}

#[test]
fn verify_json_output_is_byte_identical_across_repeated_runs_cli_inv_2() {
    // CLI-INV-2: same input + flags => byte-identical stdout in --json
    // mode.
    let fixture = corpus_fixture("three-slides.pptx");
    let first = run_xenon(&["verify", "--json", fixture.to_str().expect("utf8 path")]);
    let second = run_xenon(&["verify", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(
        first.stdout, second.stdout,
        "identical input + flags must produce byte-identical --json stdout"
    );
}

#[test]
fn verify_nonexistent_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("nonexistent_file");
    let missing = dir.join("does-not-exist.pptx");
    let output = run_xenon(&["verify", missing.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        4,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn verify_corrupt_package_is_an_operation_error_exit_2_naming_an_e_star_code() {
    let dir = scratch_dir("corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");

    let output = run_xenon(&["verify", bogus.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {stderr:?}"
    );
}

#[test]
fn verify_missing_file_argument_is_a_usage_error_exit_3() {
    let output = run_xenon(&["verify"]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn verify_unrecognized_flag_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "verify",
        fixture.to_str().expect("utf8 path"),
        "--bogus-flag",
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("--bogus-flag"));
}

#[test]
fn verify_extra_positional_argument_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["verify", fixture.to_str().expect("utf8 path"), "extra-arg"]);
    assert_eq!(exit_code(&output), 3);
}

// --------------------------- a real deck with off-slide shapes on two
// slides, in reverse geometric severity, built by hand so the diagnostic
// path (exit 1, findings in both output modes, real slide-ascending
// order) is exercised end to end against the actual compiled binary.

/// Stored-only ZIP builder -- duplicated from `inspect_cli.rs`'s own copy
/// (itself duplicated from `xenon_core::inspect`'s test-module copy --
/// see that function's own doc comment), since this integration test
/// binary cannot reach any other crate's `#[cfg(test)]`-only code, and
/// this crate's own established pattern is one small per-file duplicate
/// rather than a shared `tests/common` module neither needs for anything
/// else.
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

// Two `p:sldId` entries in document order (rId2 then rId3) over a real
// 16:9 `p:sldSz` -- the exact slide-count/order fixture shape
// `xenon_core::presentation`'s own `slide_order` unit tests confirm
// against `corpus/00_smoke/three-slides.pptx`.
const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
    <p:sldId id="257" r:id="rId3"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

const PRESENTATION_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#;

// Slide 1: one shape pushed off the *left* edge (off_x = -500000, so
// `-500000 + 1000000 = 500000 <= slide_cx` but `off_x < 0`).
const SLIDE1_OFF_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="LeftOverflow"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="-500000" y="0"/>
            <a:ext cx="1000000" cy="1000000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sld>"#;

// Slide 2: one shape pushed off the *right* edge (off_x + ext_cx =
// 11500000 + 1000000 = 12500000 > slide_cx = 12192000).
const SLIDE2_OFF_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="RightOverflow"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="11500000" y="0"/>
            <a:ext cx="1000000" cy="1000000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sld>"#;

fn off_slide_two_slide_deck() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
        ("ppt/slides/slide1.xml", SLIDE1_OFF_SLIDE_XML),
        ("ppt/slides/slide2.xml", SLIDE2_OFF_SLIDE_XML),
    ])
}

/// Real off-slide finding, human mode: exit 1 (findings at/above the
/// default `--fail-on error` threshold), the real 2-error/2-slide count
/// in the summary line, and per-diagnostic lines for **both** slides in
/// ascending slide order (ORDER, not just presence -- a bug that emitted
/// slide 2's diagnostic before slide 1's would still pass a test that
/// only checked both lines were present *somewhere*).
#[test]
fn verify_two_slide_off_slide_deck_is_exit_1_with_both_diagnostics_in_slide_order_human_mode() {
    let dir = scratch_dir("off_slide_human");
    let path = dir.join("off-slide.pptx");
    fs::write(&path, off_slide_two_slide_deck()).expect("write synthetic package");

    let output = run_xenon(&["verify", path.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        1,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2 slide(s)"), "got: {stdout:?}");
    assert!(stdout.contains("2 error(s)"), "got: {stdout:?}");

    let slide1_line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("slide 1:"))
        .unwrap_or_else(|| panic!("no 'slide 1:' diagnostic line in: {stdout:?}"));
    assert!(slide1_line.contains("off-slide"), "{slide1_line}");
    let slide2_line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("slide 2:"))
        .unwrap_or_else(|| panic!("no 'slide 2:' diagnostic line in: {stdout:?}"));
    assert!(slide2_line.contains("off-slide"), "{slide2_line}");

    // ORDER: slide 1's line must appear before slide 2's in the actual
    // byte stream, not just both be present somewhere.
    let pos1 = stdout.find(slide1_line).expect("slide1 line locates");
    let pos2 = stdout.find(slide2_line).expect("slide2 line locates");
    assert!(
        pos1 < pos2,
        "slide 1's diagnostic must print before slide 2's, got: {stdout:?}"
    );
}

/// Same real off-slide deck, `--json` mode: exit 1, one document, real
/// `errors:2`, and both diagnostics present with `slide:1` textually
/// preceding `slide:2` (Report::set_diagnostics's own documented sort
/// order, surfaced through the actual CLI, not re-sorted or reordered by
/// this command).
#[test]
fn verify_two_slide_off_slide_deck_json_reports_two_errors_in_slide_order() {
    let dir = scratch_dir("off_slide_json");
    let path = dir.join("off-slide.pptx");
    fs::write(&path, off_slide_two_slide_deck()).expect("write synthetic package");

    let output = run_xenon(&["verify", "--json", path.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        1,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: --json stdout must carry exactly one document even with findings, got: {stdout:?}"
    );
    let doc = lines[0];
    assert!(doc.contains(r#""errors":2"#), "{doc}");
    assert!(doc.contains(r#""class":"off-slide""#), "{doc}");

    let pos_slide1 = doc.find("\"slide\":1").expect("slide:1 diagnostic present");
    let pos_slide2 = doc.find("\"slide\":2").expect("slide:2 diagnostic present");
    assert!(
        pos_slide1 < pos_slide2,
        "diagnostics must be ordered by ascending slide, got: {doc}"
    );
}

/// A deck with no off-slide shapes at all (`three-slides.pptx`, already
/// proven clean above) must stay at exit 0 even though it has more than
/// one slide -- guards against a hypothetical "findings from a completely
/// unrelated fixture leak into every verify call" regression.
#[test]
fn verify_clean_multi_slide_fixture_never_reports_a_finding_from_the_off_slide_fixture() {
    let clean = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["verify", "--json", clean.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(r#""errors":0"#), "{stdout}");
    assert!(!stdout.contains("off-slide"), "{stdout}");
}
