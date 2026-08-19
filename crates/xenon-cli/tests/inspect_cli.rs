//! Integration tests for the actual, compiled `xenon` binary's `inspect`
//! subcommand (SPEC-11 v1.9 expansion's own command reference row) -- run
//! through `env!("CARGO_BIN_EXE_xenon")`, same "exercise exactly what a
//! real invocation of the CLI produces" standard `open_cli.rs`/
//! `render_cli.rs` already follow, in a separate file so this run's edits
//! stay disjoint from those pre-existing files.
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

/// Same per-test scratch-directory recipe `open_cli.rs`/`render_cli.rs`
/// already use (no `tempfile` crate; see those functions' own doc
/// comments for why).
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xenon-cli-inspect-test-{name}-{}",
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
fn inspect_reports_the_real_slide_and_master_facts_in_human_mode() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["inspect", fixture.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    // ORDER/STRUCTURE: three real, distinctly-numbered slide lines, each
    // naming its own part and layout -- not just "3 slide(s)" appearing
    // somewhere.
    assert!(
        stdout.contains("3 slide(s)"),
        "expected the 3-slide summary, got: {stdout:?}"
    );
    assert!(stdout.contains("1 master(s)"), "got: {stdout:?}");
    assert!(stdout.contains("notes-master: no"), "got: {stdout:?}");
    let slide1_line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("slide 1:"))
        .unwrap_or_else(|| panic!("no 'slide 1:' line in: {stdout:?}"));
    assert!(slide1_line.contains("slide1.xml"), "{slide1_line}");
    assert!(slide1_line.contains("slideLayout1.xml"), "{slide1_line}");
    let slide3_line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("slide 3:"))
        .unwrap_or_else(|| panic!("no 'slide 3:' line in: {stdout:?}"));
    assert!(
        slide3_line.contains("slide3.xml"),
        "slide 3's own line must name slide3.xml, not some other slide's part: {slide3_line}"
    );
}

#[test]
fn inspect_json_emits_exactly_one_document_with_slides_in_document_order() {
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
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
    // ORDER/STRUCTURE: slide1 must appear textually before slide2, which
    // must appear before slide3 -- a bug that emitted the right *set* of
    // slides in the wrong order would still pass a "contains" check alone.
    let i1 = doc.find("slide1.xml").expect("slide1.xml present");
    let i2 = doc.find("slide2.xml").expect("slide2.xml present");
    let i3 = doc.find("slide3.xml").expect("slide3.xml present");
    assert!(
        i1 < i2 && i2 < i3,
        "slides must appear in document order in the JSON, got: {doc}"
    );
    assert!(doc.contains(r#""index":1"#), "{doc}");
    assert!(doc.contains(r#""index":3"#), "{doc}");
    assert!(doc.contains("slideLayout1.xml"), "{doc}");
    assert!(doc.contains(r#""notes_master":null"#), "{doc}");
    assert!(doc.starts_with("{\"slides\":["), "{doc}");
}

#[test]
fn inspect_json_output_is_byte_identical_across_repeated_runs_cli_inv_2() {
    // CLI-INV-2: same input + flags => byte-identical stdout in --json
    // mode.
    let fixture = corpus_fixture("three-slides.pptx");
    let first = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
    let second = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&first), 0);
    assert_eq!(exit_code(&second), 0);
    assert_eq!(
        first.stdout, second.stdout,
        "identical input + flags must produce byte-identical --json stdout"
    );
}

#[test]
fn inspect_json_ids_are_pairwise_distinct_not_all_the_same_value() {
    // Overwriting/aliasing bug class: a `.map()` bug that reused one
    // slide's id for every entry would still pass a test that only
    // checks each id is *present* -- this pins that the three ids that
    // actually appear are pairwise distinct 32-hex-char strings.
    let fixture = corpus_fixture("three-slides.pptx");
    let output = run_xenon(&["inspect", "--json", fixture.to_str().expect("utf8 path")]);
    assert_eq!(exit_code(&output), 0);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let ids: Vec<&str> = stdout
        .split("\"id\":\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert!(
        ids.len() >= 4,
        "expected at least 4 ids (3 slides + 1 master), got {ids:?} from {stdout:?}"
    );
    for id in &ids {
        assert_eq!(id.len(), 32, "id {id:?} must be 32 lowercase hex chars");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "id {id:?} must be lowercase hex"
        );
    }
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            assert_ne!(
                ids[i], ids[j],
                "ids at position {i} and {j} must differ: {ids:?}"
            );
        }
    }
}

#[test]
fn inspect_nonexistent_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("inspect_nonexistent_file");
    let missing = dir.join("does-not-exist.pptx");
    let output = run_xenon(&["inspect", missing.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        4,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn inspect_corrupt_package_is_an_operation_error_exit_2_naming_an_e_star_code() {
    let dir = scratch_dir("inspect_corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");

    let output = run_xenon(&["inspect", bogus.to_str().expect("utf8 path")]);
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

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document. Same standard `open_cli.rs`'s own
/// `open_json_corrupt_package_emits_an_error_0_1_record_on_stdout_exit_2`
/// pins for `open`, checked here for `inspect` -- stage `"inspect"`, not
/// `"open"` ([`xenon_core::inspect::CliInspectError::record`]'s own doc
/// comment names the reason). The previously-existing stderr line and exit
/// code stay exactly what
/// `inspect_corrupt_package_is_an_operation_error_exit_2_naming_an_e_star_code`
/// (this file, no `--json`) already pins them to.
#[test]
fn inspect_json_corrupt_package_emits_an_error_0_1_record_on_stdout_exit_2() {
    let dir = scratch_dir("inspect_json_corrupt_package");
    let bogus = dir.join("bogus.pptx");
    fs::write(&bogus, b"this is not a zip/opc container").expect("write bogus input");

    let output = run_xenon(&["inspect", "--json", bogus.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        2,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must still name an E_* code on stderr, got: {stderr:?}"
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
    assert!(
        doc.contains(r#""name":"E_NOT_OPC""#) || doc.contains(r#""name":"E_MALFORMED_REQUIRED""#),
        "got: {doc:?}"
    );
    assert!(doc.contains(r#""stage":"inspect""#), "got: {doc:?}");
    assert!(doc.ends_with(r#""details":{}}"#), "got: {doc:?}");
}

#[test]
fn inspect_missing_file_argument_is_a_usage_error_exit_3() {
    let output = run_xenon(&["inspect"]);
    assert_eq!(exit_code(&output), 3);
}

#[test]
fn inspect_unrecognized_flag_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&[
        "inspect",
        fixture.to_str().expect("utf8 path"),
        "--bogus-flag",
    ]);
    assert_eq!(exit_code(&output), 3);
    assert!(String::from_utf8_lossy(&output.stderr).contains("--bogus-flag"));
}

// --------------------------- a part name carrying a literal `"` byte

/// Stored-only ZIP builder -- duplicated from `xenon_core::inspect`'s own
/// test-module copy (which is itself duplicated from `crate::presentation`'s
/// -- see that function's own doc comment), since this integration test
/// binary cannot reach `xenon-core`'s `#[cfg(test)]`-only code at all, and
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

const CT_XML_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#;

const PKG_RELS_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const PRESENTATION_XML_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

/// Single-quote-delimited `Target` attribute so its value can carry a raw
/// `"` byte and remain well-formed XML -- same rationale
/// `xenon_core::inspect`'s own identical fixture doc comment already
/// states.
const PRESENTATION_RELS_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target='slides/slide"1.xml'/>
</Relationships>"#;

const BARE_SLIDE_XML_QUOTE: &[u8] =
    br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

/// Decode one JSON string literal's escapes (the small subset
/// `json_escape_string` itself produces: `\"`, `\\`, `\n`, `\r`, `\t`,
/// `\u00xx`) -- just enough to prove the CLI's own output round-trips the
/// real value, not a hand-rolled full JSON parser.
fn json_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let code = u32::from_str_radix(&hex, 16).expect("valid \\u escape");
                out.push(char::from_u32(code).expect("valid scalar value"));
            }
            other => panic!("unexpected escape sequence \\{other:?} in {s:?}"),
        }
    }
    out
}

/// Extract the JSON string value of `"field":"..."` from `doc`, honoring
/// backslash-escaped quotes so an embedded `\"` does not end the value
/// early -- the exact defect this test exists to catch (a naive
/// "find the next `\"`" scan would truncate the value right at the
/// embedded quote).
fn extract_json_string_field(doc: &str, field: &str) -> String {
    let needle = format!("\"{field}\":\"");
    let start = doc
        .find(&needle)
        .unwrap_or_else(|| panic!("field {field:?} not found as a JSON string in {doc:?}"))
        + needle.len();
    let rest = &doc[start..];
    let mut end = None;
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next(); // skip the escaped character, whatever it is
        } else if c == '"' {
            end = Some(i);
            break;
        }
    }
    let end = end.unwrap_or_else(|| panic!("unterminated JSON string for {field:?} in {doc:?}"));
    json_unescape(&rest[..end])
}

/// **Real bug class, not a contrived one** (see `xenon_core::inspect`'s
/// own identical-purpose unit test doc comment for why a `"` byte in a
/// part name is a legal, if pathological, real input): proves the actual
/// compiled `xenon inspect --json` output escapes an embedded `"` byte
/// correctly -- the JSON document stays exactly one line (CLI-REQ-8), and
/// decoding the `part_name` field's own escapes back out reproduces the
/// real byte, not a truncated or corrupted value.
#[test]
fn inspect_json_escapes_a_part_name_containing_a_literal_double_quote_byte() {
    let zip = build_zip(&[
        ("[Content_Types].xml", CT_XML_QUOTE),
        ("_rels/.rels", PKG_RELS_QUOTE),
        ("ppt/presentation.xml", PRESENTATION_XML_QUOTE),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS_QUOTE),
        ("ppt/slides/slide\"1.xml", BARE_SLIDE_XML_QUOTE),
    ]);
    let dir = scratch_dir("inspect_json_quote");
    let path = dir.join("quote.pptx");
    fs::write(&path, &zip).expect("write synthetic package");

    let output = run_xenon(&["inspect", "--json", path.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "CLI-REQ-8: an unescaped embedded quote would corrupt the single-document \
         guarantee itself, got: {stdout:?}"
    );
    let doc = lines[0];
    let part_name = extract_json_string_field(doc, "part_name");
    assert!(
        part_name.ends_with("slide\"1.xml"),
        "decoded part_name must carry the real quote byte verbatim, got {part_name:?} \
         from raw JSON {doc:?}"
    );
}

#[test]
fn inspect_extra_positional_argument_is_a_usage_error_exit_3() {
    let fixture = corpus_fixture("minimal.pptx");
    let output = run_xenon(&["inspect", fixture.to_str().expect("utf8 path"), "extra-arg"]);
    assert_eq!(exit_code(&output), 3);
}
