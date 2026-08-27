//! Integration tests for the actual, compiled `xenon` binary's `verify`
//! subcommand (SPEC-11's own command reference row: "`xenon verify
//! <file>` ... report JSON (`--json`) or human summary; exit per
//! `--fail-on`") -- run through `env!("CARGO_BIN_EXE_xenon")`, the same
//! "exercise exactly what a real invocation of the CLI produces" standard
//! `render_cli.rs`/`open_cli.rs` already state.
//!
//! **What actually needs proving here, and why it needs real fixtures.**
//! The subcommand itself is thin (arg parsing + one `xenon_core::verify::
//! verify_document` call + an exit code), so a test that only ran it
//! against `corpus/00_smoke/*.pptx` would prove almost nothing: every
//! checked-in smoke fixture verifies *clean*, so every such test would
//! exit 0 and the entire `--fail-on` threshold -- the one piece of logic
//! this command owns -- would be dead weight no assertion could reach.
//! Gaps.md records exactly that risk for this flag ("can never fire").
//! So three decks are built here, and the interesting two are built to
//! carry a real, engine-detected finding:
//!
//! - a **clean** deck (one on-slide text box), the negative control;
//! - an **error** deck: the same deck with that text box pushed to a
//!   negative `a:off x`, which `xenon_verify::off_slide::detect_off_slide`
//!   reports as `class:"off-slide"`, `severity:"error"`;
//! - a **warning** deck: the clean deck whose slide's own real
//!   `slideLayout` relationship target is rewritten to a part that does
//!   not exist, which `Package::open`'s rel-graph validation reports and
//!   `xenon_core::verify::map_broken_reference` maps to
//!   `class:"broken-reference"`, `severity:"warning"`.
//!
//! The error/warning pair is what makes `--fail-on` testable rather than
//! decorative: the warning deck must **pass** the default `--fail-on
//! error` bar and **fail** `--fail-on warning`, on the same bytes, with
//! the same report. An implementation that gated on "any diagnostic at
//! all", or that ignored the flag, passes some of these tests and fails
//! others.
//!
//! **Why hand-built decks rather than corpus fixtures**: `corpus/00_smoke`
//! is a governed corpus (SPEC-20 territory, per-fixture manifest + intake
//! sign-off) that this spec "must not own", and no fixture in it carries
//! either defect. `xenon-core`'s own `verify_document_e2e.rs` /
//! `verify_broken_reference_e2e.rs` derive such decks by re-writing a real
//! corpus fixture's members through `xenon-opc`'s reader/writer -- an
//! option **not** available to this crate, because ARCH-REQ-1's edge set
//! (`crates/xenon-core/tests/layer_check.rs`) governs dev-dependencies
//! too, and `xenon-cli -> xenon-opc` is not in it. The parts below are
//! therefore transcribed from `corpus/00_smoke/minimal.pptx`'s own
//! already-proven-valid XML, assembled by the same stored-only ZIP writer
//! `media_emf_placeholder_cli.rs` already uses in this crate for the same
//! reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

/// Write `bytes` into this test's own scratch directory and hand back the
/// path, since the CLI takes a *file path*, not bytes.
fn write_deck(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write the derived deck");
    path
}

/// Minimal stored-only (uncompressed) ZIP writer -- the exact pattern
/// `media_emf_placeholder_cli.rs` (and `xenon_core::image`'s own test
/// module) already uses in this workspace, reproduced here for the
/// identical stated reason: Rust integration-test files are separate
/// crates, so there is no shared `tests/common` module to import it from.
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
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

const CONTENT_TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

/// `p:sldSz` is the slide rectangle the off-slide detector measures
/// against (`12192000 x 6858000` EMU, the real 16:9 default) -- the one
/// number every geometry assertion below depends on.
const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst>
    <p:sldMasterId id="2147483648" r:id="rId1"/>
  </p:sldMasterIdLst>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#;

const PRESENTATION_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

const SLIDE_LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

const SLIDE_LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld name="Blank">
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sldLayout>"#;

const SLIDE_MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

const SLIDE_MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr>
        <a:xfrm>
          <a:off x="0" y="0"/>
          <a:ext cx="0" cy="0"/>
          <a:chOff x="0" y="0"/>
          <a:chExt cx="0" cy="0"/>
        </a:xfrm>
      </p:grpSpPr>
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst>
    <p:sldLayoutId id="2147483649" r:id="rId1"/>
  </p:sldLayoutIdLst>
</p:sldMaster>"#;

const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Xenon Minimal">
  <a:themeElements>
    <a:clrScheme name="Xenon Minimal">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Xenon Minimal">
      <a:majorFont>
        <a:latin typeface="Calibri Light"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Calibri"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Xenon Minimal">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

/// The slide's real, resolvable `slideLayout` relationship.
const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

/// The same rels part with one character class changed: `rId1` now points
/// at `slideLayoutMissing.xml`, a part this package does not contain. The
/// deck still *opens* (a dangling rel is a diagnostic, never a fatal
/// `Package::open` class) -- which is exactly why it is a `warning`, and
/// why it is usable as the "findings below the default bar" fixture.
const SLIDE_RELS_DANGLING_LAYOUT: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayoutMissing.xml"/>
</Relationships>"#;

/// One real text box, entirely inside the `12192000 x 6858000` slide
/// rectangle: `x + cx = 914400 + 6096000 = 7010400 <= 12192000` and
/// `y + cy = 914400 + 1143000 = 2057400 <= 6858000`, so
/// `detect_off_slide`'s containment test (`rect n slide == rect`) holds
/// and nothing is reported.
///
/// **The run authors a direct `a:latin typeface="Carlito"`, deliberately**
/// (added alongside `detect_font_substitution`): this file's own theme
/// (below) names `Calibri` as its minor-latin slot, which -- left
/// unauthored here -- would make every "clean"/"error"/"warning" deck
/// built from this constant also carry a real, separate font-substitution
/// `info` finding (Calibri substituted with Carlito), the same real
/// behavior `xenon-core`'s own `engine_verify_e2e.rs`/
/// `verify_document_e2e.rs` now assert for their own analogous fixtures.
/// This file's own tests are about `--fail-on`/exit-code/JSON-shape
/// semantics, not about font-substitution specifically, and several of
/// them (`verify_accepts_every_fail_on_spelling_spec11_documents` most
/// directly: `--fail-on info` on a "clean" deck must exit 0) depend on
/// this deck being genuinely, totally diagnostic-free under every
/// currently-implemented detector -- naming the bundled family's own real
/// name keeps LR-A4 resolution an exact step-1 match
/// (`typeface_substitution`'s own doc comment), so no substitution is
/// reported, and this file stays decoupled from that unrelated class the
/// same deliberate way it already is from collision/contrast/etc.
const CLEAN_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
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
          <p:cNvPr id="2" name="TextBox 1"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="914400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"><a:latin typeface="Carlito"/></a:rPr><a:t>on slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>"#;

/// [`CLEAN_SLIDE_XML`] with exactly one field changed -- `a:off x` moved
/// from `914400` to `-2000000`, so the shape's resolved rect crosses the
/// slide's left edge. The same offset `xenon-core`'s own
/// `verify_document_e2e.rs`/`engine_verify_e2e.rs` use for their derived
/// off-slide decks. Also names `a:latin typeface="Carlito"` directly, same
/// reason and same effect as [`CLEAN_SLIDE_XML`]'s own doc comment: this
/// file's off-slide/exit-code tests stay decoupled from the unrelated
/// font-substitution class.
const OFF_SLIDE_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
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
          <p:cNvPr id="2" name="TextBox 1"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="-2000000" y="914400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"><a:latin typeface="Carlito"/></a:rPr><a:t>pushed off slide</a:t></a:r></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>"#;

fn build_deck(slide_xml: &[u8], slide_rels: &[u8]) -> Vec<u8> {
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            SLIDE_LAYOUT_RELS,
        ),
        ("ppt/slideLayouts/slideLayout1.xml", SLIDE_LAYOUT_XML),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            SLIDE_MASTER_RELS,
        ),
        ("ppt/slideMasters/slideMaster1.xml", SLIDE_MASTER_XML),
        ("ppt/theme/theme1.xml", THEME_XML),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels),
        ("ppt/slides/slide1.xml", slide_xml),
    ];
    build_zip(&members)
}

fn clean_deck() -> Vec<u8> {
    build_deck(CLEAN_SLIDE_XML, SLIDE_RELS)
}

fn error_deck() -> Vec<u8> {
    build_deck(OFF_SLIDE_SLIDE_XML, SLIDE_RELS)
}

fn warning_deck() -> Vec<u8> {
    build_deck(CLEAN_SLIDE_XML, SLIDE_RELS_DANGLING_LAYOUT)
}

/// Baseline + negative control in one: a deck with a real, correctly
/// placed shape and a resolvable layout rel verifies clean, exits 0, and
/// puts exactly one JSON document on stdout (CLI-REQ-8). Without this,
/// every "exit 1 on findings" test below would also pass against a
/// command that flagged everything.
#[test]
fn verify_json_on_a_clean_deck_is_one_document_with_no_diagnostics_exit_0() {
    let dir = scratch_dir("clean-json");
    let deck = write_deck(&dir, "clean.pptx", &clean_deck());
    let output = run_xenon(&["verify", "--json", deck.to_str().expect("utf8 path")]);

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
    assert!(
        lines[0].contains(r#""diagnostics":[]"#),
        "a clean deck must report no diagnostics: {stdout:?}"
    );
    assert!(
        lines[0].contains(r#""summary":{"errors":0,"warnings":0,"infos":0,"#),
        "the report's own counts must agree: {stdout:?}"
    );
    assert!(
        lines[0].contains(r#""document":{"slide_count":1,"#),
        "the hand-built deck really is a one-slide deck: {stdout:?}"
    );
    // CLI-REQ-10: the document is the engine's own published report
    // schema, not a CLI-private shape -- `report_version` is the field
    // spec06's dictionary says consumers dispatch on.
    assert!(
        lines[0].starts_with(r#"{"report_version":"0.1","engine":"#),
        "stdout must be the engine's own SPEC-06 report envelope: {stdout:?}"
    );
}

/// App L C.6.4's "absence-of-finding vs absence-of-looking must be
/// distinguishable downstream" note, proven end to end at this command's
/// own boundary in both output modes, not merely asserted in a doc
/// comment. `overflow` (DX-A1) and `autofit-mismatch` (one of Appendix
/// E's widening classes) are the two v0.1 `DiagnosticClass` variants this
/// workspace has no detector for at all (`xenon_core::verify`'s own
/// `UNIMPLEMENTED_CLASSES`, in that array-declaration order); this command
/// never parses a `--checks` filter of its own, so a `":filtered"` entry
/// can never appear here, and every real `verify` call names both as
/// `"overflow:not_implemented"` and `"autofit-mismatch:not_implemented"`
/// in `skipped_detectors[]` -- the tag that keeps "this detector ran and
/// found nothing" distinct from "no detector exists for this class at
/// all". A clean deck's empty `diagnostics[]` therefore does not, on its
/// own, mean this deck is clean by every v0.1 measure; the two missing
/// measures are named, not silently folded into a green report, in
/// `--json` mode (the field is part of the canonical report emitted
/// verbatim) and in human mode (one dedicated `"  skipped detector: ..."`
/// line per entry, distinct from the summary counts and from any
/// per-finding line).
#[test]
fn verify_names_the_unimplemented_classes_as_skipped_in_both_output_modes() {
    let dir = scratch_dir("skipped-detector");
    let deck = write_deck(&dir, "clean.pptx", &clean_deck());
    let path = deck.to_str().expect("utf8 path");

    let json_output = run_xenon(&["verify", "--json", path]);
    assert_eq!(
        exit_code(&json_output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&json_output.stderr)
    );
    let json_stdout = String::from_utf8_lossy(&json_output.stdout);
    assert!(
        json_stdout.contains(
            r#""skipped_detectors":["overflow:not_implemented","autofit-mismatch:not_implemented"]"#
        ),
        "both classes with no detector at all must be named, in \
         UNIMPLEMENTED_CLASSES's own array order, in --json mode's own \
         canonical report, not silently folded into a clean-looking one: \
         {json_stdout:?}"
    );

    let human_output = run_xenon(&["verify", path]);
    assert_eq!(
        exit_code(&human_output),
        0,
        "stderr: {}",
        String::from_utf8_lossy(&human_output.stderr)
    );
    let human_stdout = String::from_utf8_lossy(&human_output.stdout);
    assert!(
        human_stdout.contains("skipped detector: overflow:not_implemented"),
        "human mode must surface the identical fact as its own line, the \
         same as --json mode carries in skipped_detectors[]: {human_stdout:?}"
    );
    assert!(
        human_stdout.contains("skipped detector: autofit-mismatch:not_implemented"),
        "human mode must surface the identical fact as its own line, the \
         same as --json mode carries in skipped_detectors[]: {human_stdout:?}"
    );
}

/// The core exit-code proof: a deck with a real `error`-severity finding
/// is a **successful** verify run that exits **1** (findings at or above
/// the default `--fail-on error` bar), NOT 2 -- and the full report is
/// still on stdout, because SPEC-11's pipeline example reads it there
/// ("1 gates, 2 triages the deck"). An implementation that mapped
/// findings onto the operation-failed code, or that reported findings
/// but exited 0, fails here.
#[test]
fn verify_exits_1_not_2_when_a_real_error_finding_meets_the_default_fail_on_bar() {
    let dir = scratch_dir("error-default");
    let deck = write_deck(&dir, "off-slide.pptx", &error_deck());
    let output = run_xenon(&["verify", "--json", deck.to_str().expect("utf8 path")]);

    assert_eq!(
        exit_code(&output),
        1,
        "findings at/above --fail-on are exit 1, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.matches(r#""class":"off-slide""#).count(),
        1,
        "exactly one off-slide shape is authored in this deck: {stdout:?}"
    );
    assert!(
        stdout.contains(r#""class":"off-slide","severity":"error","slide":1,"#),
        "the finding is an error on the deck's only slide: {stdout:?}"
    );
    assert!(
        stdout.contains(r#""summary":{"errors":1,"warnings":0,"infos":0,"#),
        "the report's own counts must agree with its diagnostics: {stdout:?}"
    );
}

/// `--fail-on never` on the **same bytes**: the report is byte-identical
/// (the threshold governs the exit code only, never the machine output --
/// CLI-INV-2), but the process now exits 0. This is the test that fails
/// if `--fail-on` is parsed and then ignored, and equally if it were
/// (wrongly) allowed to filter the report.
#[test]
fn verify_fail_on_never_keeps_the_same_report_but_stops_gating() {
    let dir = scratch_dir("error-never");
    let deck = write_deck(&dir, "off-slide.pptx", &error_deck());
    let path = deck.to_str().expect("utf8 path");

    let gated = run_xenon(&["verify", "--json", path]);
    let ungated = run_xenon(&["verify", "--json", path, "--fail-on", "never"]);

    assert_eq!(exit_code(&gated), 1);
    assert_eq!(
        exit_code(&ungated),
        0,
        "--fail-on never must not gate, stderr: {}",
        String::from_utf8_lossy(&ungated.stderr)
    );
    assert_eq!(
        gated.stdout, ungated.stdout,
        "--fail-on changes the exit code only; the report bytes are identical"
    );
    assert!(
        String::from_utf8_lossy(&ungated.stdout).contains(r#""class":"off-slide""#),
        "the finding is still reported under --fail-on never"
    );
}

/// The discrimination test that makes `--fail-on` more than a boolean:
/// one deck whose only finding is a `warning` (a dangling `slideLayout`
/// relationship) must **pass** the default `error` bar and **fail** the
/// `warning` bar, on identical bytes. A command that gated on "any
/// diagnostic at all" fails the first assertion; one that gated on
/// "errors only" regardless of the flag fails the second.
#[test]
fn verify_fail_on_threshold_separates_a_warning_only_deck_from_the_default_error_bar() {
    let dir = scratch_dir("warning-threshold");
    let deck = write_deck(&dir, "dangling-layout.pptx", &warning_deck());
    let path = deck.to_str().expect("utf8 path");

    let default_bar = run_xenon(&["verify", "--json", path]);
    assert_eq!(
        exit_code(&default_bar),
        0,
        "a warning is below the default --fail-on error bar, stderr: {}",
        String::from_utf8_lossy(&default_bar.stderr)
    );
    let stdout = String::from_utf8_lossy(&default_bar.stdout);
    assert_eq!(
        stdout.matches(r#""class":"broken-reference""#).count(),
        1,
        "exactly one dangling relationship is authored in this deck: {stdout:?}"
    );
    assert!(
        stdout.contains(r#""severity":"warning""#),
        "the dangling rel is a warning, not an error: {stdout:?}"
    );
    assert!(
        stdout.contains(r#""summary":{"errors":0,"warnings":1,"infos":0,"#),
        "the report's own counts must agree: {stdout:?}"
    );

    let warning_bar = run_xenon(&["verify", "--json", path, "--fail-on", "warning"]);
    assert_eq!(
        exit_code(&warning_bar),
        1,
        "the same warning is at the --fail-on warning bar, stderr: {}",
        String::from_utf8_lossy(&warning_bar.stderr)
    );

    // "at or above", not "exactly at": --fail-on warning must gate on an
    // error-severity deck too. Reading the threshold as an equality test
    // is the natural inversion, and it would let a deck full of errors
    // through this bar.
    let error_deck_at_warning_bar = {
        let error_path = write_deck(&dir, "off-slide.pptx", &error_deck());
        run_xenon(&[
            "verify",
            "--json",
            error_path.to_str().expect("utf8 path"),
            "--fail-on",
            "warning",
        ])
    };
    assert_eq!(
        exit_code(&error_deck_at_warning_bar),
        1,
        "errors are above the warning bar, stderr: {}",
        String::from_utf8_lossy(&error_deck_at_warning_bar.stderr)
    );
}

/// Human mode (no `--json`): the summary line carries the real counts and
/// each finding gets its own line naming severity, class and slide. The
/// exit code is the same contract as `--json` mode -- the threshold is
/// not a JSON-mode-only feature.
#[test]
fn verify_human_mode_names_the_finding_and_uses_the_same_exit_code() {
    let dir = scratch_dir("human-mode");
    let deck = write_deck(&dir, "off-slide.pptx", &error_deck());
    let output = run_xenon(&["verify", deck.to_str().expect("utf8 path")]);

    assert_eq!(exit_code(&output), 1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("1 slide(s), 1 error(s), 0 warning(s), 0 info(s)"),
        "human summary must carry the real counts: {stdout:?}"
    );
    assert!(
        stdout.contains("slide 1: error off-slide:"),
        "each finding gets a line naming slide, severity and class: {stdout:?}"
    );
}

/// Exit 2 is reserved for a run that could not be performed at all. Bytes
/// that are not an OPC container fail inside `Package::open`, before any
/// detector runs, and CLI-REQ-2 requires the `E_*` symbol on stderr.
#[test]
fn verify_non_opc_input_is_an_operation_error_exit_2_naming_an_e_star_code() {
    let dir = scratch_dir("non-opc");
    let bogus = write_deck(&dir, "bogus.pptx", b"this is not a zip/opc container");
    let output = run_xenon(&["verify", bogus.to_str().expect("utf8 path")]);

    assert_eq!(exit_code(&output), 2);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("E_NOT_OPC") || stderr.contains("E_MALFORMED_REQUIRED"),
        "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {stderr:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "nothing goes to stdout on a failed run: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// SPEC-11's own "Self-contained machine-output contract": under `--json`,
/// a failed operation's error record belongs on stdout as its own JSON
/// document. `verify_non_opc_input_is_an_operation_error_exit_2_naming_an_
/// e_star_code` above (no `--json`) already pins that the non-`--json`
/// failure path's stderr line and exit code, and that stdout stays empty;
/// this is the same failure with `--json` added, pinning that stdout now
/// carries the real `XnError::record()` bytes instead, while stderr and
/// the exit code are unchanged.
#[test]
fn verify_json_non_opc_input_emits_an_error_0_1_record_on_stdout_exit_2() {
    let dir = scratch_dir("non-opc-json");
    let bogus = write_deck(&dir, "bogus.pptx", b"this is not a zip/opc container");
    let output = run_xenon(&["verify", "--json", bogus.to_str().expect("utf8 path")]);

    assert_eq!(exit_code(&output), 2);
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
    assert!(doc.contains(r#""stage":"verify""#), "got: {doc:?}");
    assert!(doc.ends_with(r#""details":{}}"#), "got: {doc:?}");
}

/// A file this process could not read never reached the engine, so it is
/// I/O (4), not an engine finding (2) -- the v1.9 exit-code matrix's own
/// category 4 ("file unreadable"), the same reading `open`/`inspect`
/// already apply.
#[test]
fn verify_nonexistent_file_is_an_io_error_exit_4() {
    let dir = scratch_dir("missing-file");
    let missing = dir.join("does-not-exist.pptx");
    let output = run_xenon(&["verify", missing.to_str().expect("utf8 path")]);
    assert_eq!(
        exit_code(&output),
        4,
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every argument-parsing rejection is exit 3, including the SPEC-11
/// flags this command deliberately does **not** implement: `--no-raster`
/// and friends are rejected rather than silently accepted as no-ops, so a
/// pipeline that passes them learns immediately instead of believing it
/// switched something off.
#[test]
fn verify_usage_errors_are_exit_3_including_the_unimplemented_spec11_flags() {
    let dir = scratch_dir("usage-errors");
    let deck = write_deck(&dir, "clean.pptx", &clean_deck());
    let path = deck.to_str().expect("utf8 path");

    assert_eq!(exit_code(&run_xenon(&["verify"])), 3, "missing FILE");
    assert_eq!(
        exit_code(&run_xenon(&["verify", path, "extra-arg"])),
        3,
        "extra positional"
    );

    for flag in ["--no-raster", "--bundle", "--reference", "--checks"] {
        let output = run_xenon(&["verify", path, flag]);
        assert_eq!(
            exit_code(&output),
            3,
            "SPEC-11 flag {flag} is not implemented and must be rejected, not ignored"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(flag),
            "the rejection must name the flag it rejected"
        );
    }

    let bad_level = run_xenon(&["verify", path, "--fail-on", "sometimes"]);
    assert_eq!(
        exit_code(&bad_level),
        3,
        "an unknown --fail-on level is a usage error, not a silent default"
    );
    assert!(
        String::from_utf8_lossy(&bad_level.stderr).contains("sometimes"),
        "the rejection must name the value it rejected"
    );

    assert_eq!(
        exit_code(&run_xenon(&["verify", path, "--fail-on"])),
        3,
        "--fail-on with no value"
    );
}

/// Every `--fail-on` spelling SPEC-11 documents is accepted -- the flag's
/// two documented value lists disagree (v1.5 `error|warning|info`, v1.9
/// `error|warning|never`), and this command accepts the union rather than
/// turning one spec section's own spelling into a usage error. Checked on
/// the clean deck so this test is about *acceptance*, not gating.
#[test]
fn verify_accepts_every_fail_on_spelling_spec11_documents() {
    let dir = scratch_dir("fail-on-spellings");
    let deck = write_deck(&dir, "clean.pptx", &clean_deck());
    let path = deck.to_str().expect("utf8 path");
    for level in ["error", "warning", "info", "never"] {
        let output = run_xenon(&["verify", path, "--fail-on", level]);
        assert_eq!(
            exit_code(&output),
            0,
            "--fail-on {level} on a clean deck must be accepted and exit 0, stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// CLI-INV-2: same input + flags => byte-identical stdout in `--json`
/// mode, including when the report carries findings (the report embeds
/// derived `diagnostic_id` hashes and a sorted diagnostics array, both of
/// which a non-deterministic assembly could perturb between runs).
#[test]
fn verify_json_output_is_byte_identical_across_repeated_runs_cli_inv_2() {
    let dir = scratch_dir("determinism");
    let deck = write_deck(&dir, "off-slide.pptx", &error_deck());
    let path = deck.to_str().expect("utf8 path");
    let first = run_xenon(&["verify", "--json", path]);
    let second = run_xenon(&["verify", "--json", path]);
    assert_eq!(exit_code(&first), 1);
    assert_eq!(exit_code(&second), 1);
    assert_eq!(
        first.stdout, second.stdout,
        "identical input + flags must produce byte-identical --json stdout"
    );
}
