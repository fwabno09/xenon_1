//! Tests for `xenon_model::loss::detect_losses` (SPEC-03 Algorithm IO-A4,
//! the zero-silent-loss detector) -- see that module's own doc comment for
//! the full scope statement this test file exercises against.
//!
//! Fixture-building helpers here (`build_zip`, `CT_XML`, `PKG_RELS`,
//! `PRESENTATION_XML`) intentionally mirror
//! `crates/xenon-model/tests/edit.rs`'s own private helpers of the same
//! name/shape -- Rust integration test binaries do not share code across
//! files without a `tests/common/` module, and duplicating this small,
//! already-proven ZIP-fixture scaffolding is simpler and lower-risk than
//! introducing shared test infrastructure for one new file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    set_run_color_and_reserialize, set_run_style_and_reserialize, set_run_text_and_reserialize,
    set_shape_transform_and_reserialize, RunStyleEdit, ShapeTransformEdit,
};
use xenon_model::loss::{detect_losses, DeltaKind, EditOpKind, EditTarget, LossDetectError};
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};

// ------------------------------------------------------------- ZIP fixtures

/// The smallest-package-that-opens hand-built ZIP pattern
/// `crates/xenon-model/tests/edit.rs`'s own `build_zip` already establishes
/// (Stored, method 0 -- compression method is irrelevant to what's under
/// test here).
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

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const PRESENTATION_XML: &[u8] =
    br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

/// One shape per run-level op scenario: `id=2` already-authored color
/// (`112233`, the replace path); `id=3` no color at all (the fresh-insert
/// path); `id=4..=7` self-closing `a:rPr` with no `b`/`i`/`u`/`sz`
/// (fresh-attribute-insert path for each); `id=8` already-authored text
/// ("Hello", the replace path); `id=9` a run with NO `a:t` at all (the
/// fresh-insert path); `id=10` a bystander run ("Untouched") for the
/// adversarial "an unrelated shape's own run also changed" tests; `id=11`
/// bare `a:rPr` for the combined color+bold+italic-in-one-call test;
/// `id=12` TWO runs in one paragraph ("First"/"Second") for the
/// adversarial "a SECOND run in the SAME paragraph also changed" test.
const SLIDE_RUN_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="ColorReplace"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:rPr><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="ColorFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="BoldFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="ItalicFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="UnderlineFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="SizeFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="TextReplace"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="TextFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="10" name="Bystander"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Untouched</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="11" name="ComboBase"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="TwoRuns"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>First</a:t></a:r><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Second</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn run_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_RUN_XML),
    ])
}

/// One shape per shape-transform op scenario: `id=2` already-authored
/// `a:xfrm` with `a:off`/`a:ext` only (the replace path for offset/
/// extent); `id=3` NO `p:spPr` xfrm at all (the fresh-`a:xfrm`-insert path,
/// reused across offset/extent/rotation fresh-insert tests -- each test
/// starts from a fresh copy of this package, so reuse across tests is
/// safe); `id=4` an already-authored `a:xfrm` with `rot`/`flipH`/`flipV`
/// ALSO already authored at their own explicit defaults (the replace path
/// for rotation/flip); `id=5` a bystander shape with its own `a:xfrm`, for
/// the adversarial "an unrelated shape's own transform also changed" test.
const SLIDE_XFRM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="XfrmReplace"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="XfrmFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="XfrmAttrsReplace"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="0" flipH="0" flipV="0"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="Bystander"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn xfrm_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XFRM_XML),
    ])
}

fn shape_id(cnvpr_id: u32) -> ObjectId {
    ObjectId::derive_shape(SLIDE_PART, cnvpr_id)
}

fn run_target(cnvpr_id: u32, run_index: u32) -> EditTarget {
    EditTarget::Run {
        shape_id: shape_id(cnvpr_id),
        paragraph_index: 0,
        run_index,
    }
}

fn shape_target(cnvpr_id: u32) -> EditTarget {
    EditTarget::Shape {
        shape_id: shape_id(cnvpr_id),
    }
}

/// Rebuild a synthetic package (Stored/method-0, via [`build_zip`]) with
/// exactly one member's content replaced -- every OTHER member's own
/// content is read back via the real container reader
/// ([`read_member_bytes`], decompressing if needed) and re-stored
/// unchanged. Used only to simulate "some part other than the one a real
/// edit touched changed too" (a scenario no real `xenon_model::edit`
/// function can currently produce, by construction -- see
/// `detects_an_unexpected_change_to_a_different_part_as_unexplained`).
fn corrupt_a_different_member(pptx_bytes: &[u8], member_name: &str, new_content: &[u8]) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inv = read_inventory(pptx_bytes, &limits).expect("read_inventory");
    let mut owned: Vec<(String, Vec<u8>)> = Vec::new();
    for m in &inv.members {
        let name = String::from_utf8(m.name_raw.clone()).expect("utf8 member name");
        let bytes = if name == member_name {
            new_content.to_vec()
        } else {
            read_member_bytes(pptx_bytes, m, &limits)
                .expect("read_member_bytes")
                .bytes
        };
        owned.push((name, bytes));
    }
    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    build_zip(&refs)
}

// ------------------------------------------------------ per-op clean tests
//
// Each of these calls the real edit.rs function, then detect_losses with
// the correct EditOpKind(s), and asserts unexplained is EMPTY (the edit is
// fully explained by its own contract) and explained is non-empty
// (something real was actually detected and matched).

#[test]
fn run_color_set_replace_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(2, 0);
    let edited = set_run_color_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        (0x25, 0x95, 0xDD),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunColorSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary.unexplained.is_empty(),
        "unexplained must be empty: {:?}",
        summary.unexplained
    );
    assert!(!summary.explained.is_empty(), "explained must be non-empty");
}

#[test]
fn run_color_set_fresh_insert_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(3, 0);
    let edited = set_run_color_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        (0x00, 0xAA, 0xBB),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunColorSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:solidFill")),
        "expected a fresh a:solidFill insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn run_bold_set_fresh_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(4, 0);
    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunBoldSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn run_italic_set_fresh_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(5, 0);
    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            italic: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunItalicSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn run_underline_set_fresh_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(6, 0);
    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunUnderlineSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn run_size_set_fresh_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(7, 0);
    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            size_centipt: Some(3600),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunSizeSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn run_text_set_replace_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(8, 0);
    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, target.shape_id(), 0, 0, "Goodbye")
            .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunTextSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::TextChanged { .. })),
        "expected a TextChanged row among explained: {:?}",
        summary.explained
    );
}

#[test]
fn run_text_set_fresh_insert_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(9, 0);
    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, target.shape_id(), 0, 0, "New")
            .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunTextSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:t")),
        "expected a fresh a:t insertion among explained rows: {:?}",
        summary.explained
    );
}

/// Text containing characters that XML escapes (`&`, `<`, `>`) forces
/// `RawTree` to split `a:t`'s own content into `Text`/`Ref`/`Text` sibling
/// nodes rather than one `Text` node (see `xenon_model::loss`'s own module
/// doc comment, "Text-content comparison" section) -- this proves the
/// span-based compare handles that split correctly (still exactly one
/// explained `TextChanged` row, not a spurious element-count finding).
#[test]
fn run_text_set_with_escaped_characters_is_still_explained_as_one_text_change() {
    let original = run_fixture_pkg();
    let target = run_target(8, 0);
    let edited = set_run_text_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        "Tom & Jerry <ok>",
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunTextSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert_eq!(
        summary.explained.len(),
        1,
        "expected exactly one explained row despite the escaped text splitting into \
         multiple Text/Ref nodes: {:?}",
        summary.explained
    );
    assert!(matches!(
        &summary.explained[0].kind,
        DeltaKind::TextChanged { .. }
    ));
}

#[test]
fn combined_color_bold_italic_in_one_call_is_explained() {
    let original = run_fixture_pkg();
    let target = run_target(11, 0);
    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((0x11, 0x22, 0x33)),
            bold: Some(true),
            italic: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[
            EditOpKind::RunColorSet,
            EditOpKind::RunBoldSet,
            EditOpKind::RunItalicSet,
        ],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.len() >= 3,
        "expected at least 3 explained deltas (color insert + b + i): {:?}",
        summary.explained
    );
}

#[test]
fn shape_offset_set_replace_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(2);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            off: Some((500, 600)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeOffsetSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn shape_offset_set_fresh_xfrm_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            off: Some((10, 20)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeOffsetSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:xfrm")),
        "expected a fresh a:xfrm insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_extent_set_replace_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(2);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            ext: Some((700, 800)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeExtentSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn shape_extent_set_fresh_xfrm_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            ext: Some((50, 60)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeExtentSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:xfrm")),
        "expected a fresh a:xfrm insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_rotation_set_replace_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(4);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            rot_60kdeg: Some(5_400_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeRotationSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

#[test]
fn shape_rotation_set_fresh_xfrm_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            rot_60kdeg: Some(1_800_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeRotationSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:xfrm")),
        "expected a fresh a:xfrm insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_flip_h_and_v_set_together_is_explained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(4);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            flip_h: Some(true),
            flip_v: Some(true),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFlipHSet, EditOpKind::ShapeFlipVSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.len() >= 2,
        "expected at least 2 explained deltas (flipH + flipV): {:?}",
        summary.explained
    );
}

// ------------------------------------------------- adversarial tests (core)
//
// The single most important test category: prove detect_losses actually
// CATCHES a real, deliberately-introduced unexplained loss.

/// Claim only `RunTextSet` on shape `id=12`'s FIRST run, but a SECOND real
/// edit call also changes that SAME shape's SECOND run (same paragraph) --
/// a completely real, uncontrived "after" package (two genuine
/// `set_run_text_and_reserialize` calls), just under-claimed
/// `applied_ops`. `unexplained` must be non-empty and must identify the
/// second run's own change; the first run's own legitimate change must
/// still be explained.
#[test]
fn detects_an_unclaimed_second_run_text_change_in_the_same_paragraph_as_unexplained() {
    let original = run_fixture_pkg();
    let shape = shape_id(12);

    let step1 = set_run_text_and_reserialize(&original, SLIDE_PART, shape, 0, 0, "First-edited")
        .expect("edit run 0 must succeed");
    let step2 = set_run_text_and_reserialize(&step1, SLIDE_PART, shape, 0, 1, "Second-edited")
        .expect("edit run 1 must succeed");

    let claimed_target = run_target(12, 0);
    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(claimed_target),
        &[EditOpKind::RunTextSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "the second run's own unclaimed text change must be caught as unexplained"
    );
    assert!(
        summary
            .unexplained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::TextChanged { .. }) && r.path.contains("a:r#1")),
        "the unexplained row must identify the SECOND run (a:r#1), not the claimed \
         first run: {:?}",
        summary.unexplained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::TextChanged { .. }) && r.path.contains("a:r#0")),
        "the claimed first run's own legitimate change must still be explained: {:?}",
        summary.explained
    );
}

/// Claim only `RunTextSet`, but the SAME run's own `a:rPr` also picks up an
/// unrelated, unclaimed bold change (a second, real
/// `set_run_style_and_reserialize` call layered on top). `unexplained`
/// must be non-empty and identify the bold attribute change specifically.
#[test]
fn detects_an_unclaimed_bold_change_alongside_a_claimed_text_change_as_unexplained() {
    let original = run_fixture_pkg();
    let target = run_target(8, 0);

    let step1 =
        set_run_text_and_reserialize(&original, SLIDE_PART, target.shape_id(), 0, 0, "Goodbye")
            .expect("text edit must succeed");
    let step2 = set_run_style_and_reserialize(
        &step1,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("style edit must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunTextSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "the unclaimed bold change must be caught as unexplained"
    );
    assert!(
        summary.unexplained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, .. } if attr == "b"
        )),
        "expected an unexplained AttributeAdded(b) row: {:?}",
        summary.unexplained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::TextChanged { .. })),
        "the claimed text change must still be explained: {:?}",
        summary.explained
    );
}

/// Claim only `ShapeOffsetSet` on shape `id=2`, but a SECOND real
/// `set_shape_transform_and_reserialize` call also moves the bystander
/// shape `id=5`. `unexplained` must identify the bystander's own change.
#[test]
fn detects_an_unclaimed_bystander_shape_transform_as_unexplained() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(2);
    let bystander = shape_id(5);

    let step1 = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            off: Some((999, 999)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit target shape must succeed");
    let step2 = set_shape_transform_and_reserialize(
        &step1,
        SLIDE_PART,
        bystander,
        ShapeTransformEdit {
            off: Some((1, 1)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit bystander shape must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeOffsetSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "the bystander shape's own unclaimed move must be caught as unexplained"
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::AttributeChanged { attr, .. } if attr == "x" || attr == "y")),
        "the claimed target shape's own legitimate move must still be explained: {:?}",
        summary.explained
    );
}

/// The exact false-negative an independent review found and demonstrated
/// by direct execution: a SINGLE `set_shape_transform_and_reserialize`
/// call against a shape with no prior `a:xfrm` bundles BOTH `off` and
/// `rot_60kdeg` into one freshly-inserted `<a:xfrm>` element (one real
/// transaction, not two separate edits) -- but `applied_ops` claims only
/// `ShapeRotationSet`, deliberately omitting `ShapeOffsetSet` even though
/// the offset was genuinely part of the same call. Before the fix this
/// test exists to pin (`emit_inserted_subtree` replacing one coarse,
/// attribute-blind `ElementInserted` row with a full per-attribute
/// decomposition), this reported fully clean: the shared `fresh_xfrm`
/// contract clause let `ShapeRotationSet` alone explain the WHOLE fresh
/// element regardless of which attributes it actually carried.
#[test]
fn detects_an_unclaimed_offset_bundled_into_the_same_fresh_xfrm_as_a_claimed_rotation() {
    let original = xfrm_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        ShapeTransformEdit {
            off: Some((123, 456)),
            rot_60kdeg: Some(1_800_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeRotationSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "the unclaimed offset bundled into the same fresh a:xfrm as the \
         claimed rotation must be caught as unexplained, not silently \
         waved through by the shared fresh-insert signal: {:?}",
        summary
    );
    assert!(
        summary
            .unexplained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::AttributeAdded { attr, .. } if attr == "x" || attr == "y")),
        "the unexplained row(s) must specifically name the offset's own \
         x/y attributes, not just some unrelated delta: {:?}",
        summary.unexplained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::AttributeAdded { attr, .. } if attr == "rot")),
        "the claimed rotation must still be explained on its own merits: {:?}",
        summary.explained
    );
}

// ---------------------------------------------------------- other-part test

/// A part OTHER than the touched one changing unexpectedly must be caught
/// as unexplained -- the "every other part must stay byte-identical" half
/// of the detector. Combines a real, legitimate edit (still explained) with
/// a hand-corrupted `ppt/presentation.xml` (unexplained, wrong part
/// entirely).
#[test]
fn detects_an_unexpected_change_to_a_different_part_as_unexplained() {
    let original = run_fixture_pkg();
    let target = run_target(2, 0);
    let edited = set_run_color_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id(),
        0,
        0,
        (0x25, 0x95, 0xDD),
    )
    .expect("edit must succeed");

    const TAMPERED_PRESENTATION: &[u8] =
        br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldIdLst/></p:presentation>"#;
    let corrupted =
        corrupt_a_different_member(&edited, "ppt/presentation.xml", TAMPERED_PRESENTATION);

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunColorSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary
            .unexplained
            .iter()
            .any(|r| r.part == "/ppt/presentation.xml" && r.kind == DeltaKind::PartContentChanged),
        "the tampered presentation.xml must be reported as unexplained: {:?}",
        summary.unexplained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::AttributeChanged { attr, .. } if attr == "val")),
        "the legitimate color edit must still be explained despite the unrelated \
         corruption elsewhere: {:?}",
        summary.explained
    );
}

// -------------------------------------------------------------- error paths

#[test]
fn detect_losses_reports_a_clean_error_for_an_unknown_touched_part() {
    let original = run_fixture_pkg();
    let result = detect_losses(
        &original,
        &original,
        "/ppt/slides/does-not-exist.xml",
        None,
        &[],
    );
    assert!(
        matches!(result, Err(LossDetectError::PartNotFound { .. })),
        "an unknown touched_part must be a named error, not a panic: {result:?}"
    );
}

#[test]
fn detect_losses_reports_a_clean_error_for_an_unresolvable_target() {
    let original = run_fixture_pkg();
    let bogus = EditTarget::Shape {
        shape_id: ObjectId::derive_shape(SLIDE_PART, 999),
    };
    let result = detect_losses(
        &original,
        &original,
        SLIDE_PART,
        Some(bogus),
        &[EditOpKind::ShapeOffsetSet],
    );
    assert!(
        matches!(result, Err(LossDetectError::TargetNotFound { .. })),
        "an unresolvable target must be a named error, not a panic: {result:?}"
    );
}
