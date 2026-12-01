//! Tests for `xenon_model::loss::detect_losses` (SPEC-03 Algorithm IO-A4,
//! the zero-silent-loss detector) — see that module's own doc comment for
//! the full scope statement this test file exercises against.
//!
//! Fixture-building helpers here (`build_zip`, `CT_XML`, `PKG_RELS`,
//! `PRESENTATION_XML`) intentionally mirror
//! `crates/xenon-model/tests/edit.rs`'s own private helpers of the same
//! name/shape — Rust integration test binaries do not share code across
//! files without a `tests/common/` module, and duplicating this small,
//! already-proven ZIP-fixture scaffolding is simpler and lower-risk than
//! introducing shared test infrastructure for one new file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    add_shape_and_reserialize, add_title_and_reserialize, delete_paragraph_and_reserialize,
    delete_run_and_reserialize, delete_shape_and_reserialize, duplicate_shape_and_reserialize,
    group_shapes_and_reserialize, insert_paragraph_and_reserialize, insert_run_and_reserialize,
    reorder_shape_z_order_and_reserialize, set_paragraph_alignment_and_reserialize,
    set_paragraph_bullet_and_reserialize, set_run_color_and_reserialize,
    set_run_style_and_reserialize, set_run_text_and_reserialize, set_shape_fill_and_reserialize,
    set_shape_line_and_reserialize, set_shape_shadow_and_reserialize,
    set_shape_transform_and_reserialize, set_slide_background_and_reserialize,
    ungroup_shapes_and_reserialize, NewShapeKind, NewShapeSpec, ParagraphBulletEdit, RunStyleEdit,
    ShapeFillEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit, SlideBackgroundEdit,
    ZOrderMove,
};
use xenon_model::loss::{detect_losses, DeltaKind, EditOpKind, EditTarget, LossDetectError};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::AlignKind;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};

// ------------------------------------------------------------- ZIP fixtures

/// The smallest-package-that-opens hand-built ZIP pattern
/// `crates/xenon-model/tests/edit.rs`'s own `build_zip` already establishes
/// (Stored, method 0 — compression method is irrelevant to what's under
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

/// Three top-level shapes for [`EditOpKind::ShapesReordered`]'s own tests:
/// `id=101`/`102`/`103` ("First"/"Second"/"Third"), each with its own
/// DISTINCT text -- unlike `SLIDE_RUN_XML`'s many identical-content
/// "Hello" shapes, this fixture makes a same-tag z-order permutation among
/// its three `p:sp` siblings unambiguous to verify byte-for-byte (which
/// exact shape landed where) without any risk of a marker string matching
/// more than one shape.
const SLIDE_ZORDER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="101" name="First"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>First</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="102" name="Second"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Second</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="103" name="Third"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Third</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

/// [`SLIDE_ZORDER_XML`]'s positioned twin: the same three text boxes, ids,
/// names and text, but each with an `a:xfrm` of its own.
///
/// **Why a second fixture rather than editing the first.** The z-order
/// fixture's shapes deliberately have empty `<p:spPr/>` -- position is
/// irrelevant to reordering -- and seven tests share it. Grouping is
/// different: `group_shapes` now refuses a member with no position of its
/// own (`EditError::GroupTargetHasNoXfrm`), because it used to union a
/// fabricated `(0, 0)` into the group's box and build a group
/// `ungroup_shapes` then could not dissolve. The grouping loss tests below
/// were quietly exercising exactly that fabrication; they need real
/// positions, and giving them their own fixture leaves the z-order tests
/// testing what they always tested.
const SLIDE_GROUPABLE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="101" name="First"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100000" y="100000"/><a:ext cx="200000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>First</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="102" name="Second"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="400000" y="100000"/><a:ext cx="200000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Second</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="103" name="Third"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100000" y="400000"/><a:ext cx="200000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Third</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
fn groupable_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_GROUPABLE_XML),
    ])
}

fn zorder_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_ZORDER_XML),
    ])
}

/// One shape per shape-transform op scenario: `id=2` already-authored
/// `a:xfrm` with `a:off`/`a:ext` only (the replace path for offset/
/// extent); `id=3` NO `p:spPr` xfrm at all (the fresh-`a:xfrm`-insert path,
/// reused across offset/extent/rotation fresh-insert tests — each test
/// starts from a fresh copy of this package, so reuse across tests is
/// safe); `id=4` an already-authored `a:xfrm` with `rot`/`flipH`/`flipV`
/// ALSO already authored at their own explicit defaults (the replace path
/// for rotation/flip); `id=5` a bystander shape with its own `a:xfrm`, for
/// the adversarial "an unrelated shape's own transform also changed" test.
const SLIDE_XFRM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="XfrmReplace"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="XfrmFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="XfrmAttrsReplace"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="0" flipH="0" flipV="0"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="Bystander"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

/// A slide with one picture (`id=2`, a `p:pic` with its `p:blipFill` and a
/// `p:spPr` carrying an `a:xfrm` and the geometry and no-fill children an
/// export from a web editor writes) and one bystander shape (`id=3`).
const SLIDE_PIC_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:pic><p:nvPicPr><p:cNvPr id="2" name="Photo"/><p:cNvPicPr preferRelativeResize="0"/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId3"><a:alphaModFix/></a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="4873110" y="621025"/><a:ext cx="3901439" cy="3901439"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr></p:pic><p:sp><p:nvSpPr><p:cNvPr id="3" name="Bystander"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn pic_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_PIC_XML),
    ])
}

/// A slide with a table frame (`id=2`, a `p:graphicFrame` holding an
/// `a:tbl`, as a Google Slides export writes one) and a bystander shape.
const SLIDE_FRAME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 2"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="685800" y="900000"/><a:ext cx="7772400" cy="4400000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid><a:gridCol w="3886200"/><a:gridCol w="3886200"/></a:tblGrid><a:tr h="1466667"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Col 1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Col 2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame><p:sp><p:nvSpPr><p:cNvPr id="3" name="Bystander"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn frame_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_FRAME_XML),
    ])
}

fn xfrm_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XFRM_XML),
    ])
}

/// One shape per `p:spPr`-slot / paragraph-alignment op scenario, all in
/// one part so a single fixture serves every test below (each test starts
/// from its own fresh copy, so shape reuse across tests is safe -- the same
/// posture [`SLIDE_XFRM_XML`]'s own comment already states).
///
/// `id=2` empty `<p:spPr/>` (the fill fresh-insert path); `id=3` an
/// already-authored `a:solidFill` (the solid-replace and solid->noFill
/// paths); `id=4` an already-authored `a:noFill` (the noFill->solid path);
/// `id=5` empty `<p:spPr/>` (the `a:ln` fresh-insert path, where ONE call
/// bundles both line fields into one new element); `id=6` an
/// already-authored `a:ln` carrying both `@w` and a nested `a:solidFill`
/// (the line replace path); `id=7` empty `<p:spPr/>` (the shadow
/// fresh-insert path); `id=8` an already-authored `a:effectLst`/
/// `a:outerShdw` (the shadow replace and removal paths); `id=9` an
/// `a:effectLst` carrying an `a:glow` this crate never parses (the
/// documented wholesale-discard adversarial test); `id=10` a bystander
/// shape with its own `a:solidFill` (the "an unrelated shape's own fill
/// also changed" adversarial test); `id=11` a paragraph with NO `a:pPr`
/// (the alignment fresh-insert path); `id=12` a paragraph whose `a:pPr`
/// already carries BOTH `@lvl` and `@algn` (the alignment change path, the
/// alignment removal path, and the "`@lvl` must pass through untouched"
/// property); `id=13` TWO paragraphs (the "a SECOND paragraph was also
/// aligned" adversarial test, and — reused, a fresh copy each time,
/// [`sppr_fixture_pkg`]'s own established safe-reuse posture — the
/// [`EditOpKind::ParagraphDeleted`] clean test, deleting its own LAST
/// paragraph); `id=14` a paragraph with NO `a:pPr` at all (the
/// [`EditOpKind::ParagraphBulletSet`] fresh-`a:pPr` insert path); `id=15` a
/// paragraph whose `a:pPr` already carries `@lvl` AND an `a:buChar` (the
/// [`EditOpKind::ParagraphBulletSet`] kind-change replace path, and the
/// "`@lvl` must pass through untouched" property one level down from
/// `id=12`'s own).
const SLIDE_SPPR_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="FillFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="FillSolid"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="FillNone"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:noFill/></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="LineFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="LineExisting"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:ln></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="ShadowFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="ShadowExisting"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:effectLst><a:outerShdw blurRad="10" dist="20" dir="30"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="ShadowWithGlow"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:effectLst><a:glow rad="100"><a:srgbClr val="FFFF00"/></a:glow></a:effectLst></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="10" name="FillBystander"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="11" name="AlignFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>A</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="AlignExisting"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr lvl="1" algn="ctr"/><a:r><a:rPr lang="en-US" dirty="0"/><a:t>B</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="13" name="TwoParas"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>One</a:t></a:r></a:p><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Two</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="14" name="BulletFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>C</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="15" name="BulletReplace"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr lvl="1"><a:buChar char="-"/></a:pPr><a:r><a:rPr lang="en-US" dirty="0"/><a:t>D</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn sppr_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_SPPR_XML),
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

fn para_target(cnvpr_id: u32, paragraph_index: u32) -> EditTarget {
    EditTarget::Paragraph {
        shape_id: shape_id(cnvpr_id),
        paragraph_index,
    }
}

/// A [`ShapeShadowEdit`] with every required field filled -- that type has
/// no `Default`/partial shape (its own doc comment: every field is
/// required, the whole `EG_EffectProperties` slot is replaced wholesale),
/// so the tests below vary only what they actually mean to vary.
fn shadow(rgb_hex: &str, blur_emu: i64) -> ShapeShadowEdit {
    ShapeShadowEdit {
        rgb_hex: rgb_hex.to_string(),
        alpha_pct1000: 55_000,
        blur_emu,
        dist_emu: 44_000,
        direction_60kdeg: 2_700_000,
    }
}

/// Rebuild a synthetic package (Stored/method-0, via [`build_zip`]) with
/// exactly one member's content replaced — every OTHER member's own
/// content is read back via the real container reader
/// ([`read_member_bytes`], decompressing if needed) and re-stored
/// unchanged. Used only to simulate "some part other than the one a real
/// edit touched changed too" (a scenario no real `xenon_model::edit`
/// function can currently produce, by construction — see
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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

/// A highlight can be taken off again, and the detector reads that as the
/// op it is: the one `a:highlight` gone from the target run's `a:rPr`,
/// nothing else in the part changed, nothing unexplained. Set first and
/// then removed, so the removal is of a highlight this test itself can
/// see arrive.
#[test]
fn run_highlight_removed_is_explained_and_leaves_no_highlight_behind() {
    let original = run_fixture_pkg();
    let target = run_target(4, 0);
    let shape = target.shape_id().expect("test target always names a shape");
    let lit = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape,
        0,
        0,
        RunStyleEdit {
            highlight_rgb: Some((255, 233, 74)),
            ..RunStyleEdit::default()
        },
    )
    .expect("setting a highlight must succeed");
    let slide = |pkg: &[u8]| {
        let limits = OpcLimits::default();
        let inventory = read_inventory(pkg, &limits).expect("a readable package");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
            .expect("the slide part");
        let bytes = read_member_bytes(pkg, entry, &limits)
            .expect("the slide member")
            .bytes;
        String::from_utf8(bytes).expect("utf-8 xml")
    };
    assert!(
        slide(&lit).contains("<a:highlight>"),
        "sanity: the highlight arrived"
    );

    let cleared = set_run_style_and_reserialize(
        &lit,
        SLIDE_PART,
        shape,
        0,
        0,
        RunStyleEdit {
            highlight_clear: true,
            ..RunStyleEdit::default()
        },
    )
    .expect("removing the highlight must succeed");
    assert!(
        !slide(&cleared).contains("a:highlight"),
        "{}",
        slide(&cleared)
    );

    let summary = detect_losses(
        &lit,
        &cleared,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunHighlightSet],
    )
    .expect("detect_losses must succeed");
    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:highlight")),
        "{:?}",
        summary.explained
    );

    // Removing what is not there changes nothing at all.
    let again = set_run_style_and_reserialize(
        &cleared,
        SLIDE_PART,
        shape,
        0,
        0,
        RunStyleEdit {
            highlight_clear: true,
            ..RunStyleEdit::default()
        },
    )
    .expect("removing an absent highlight must succeed");
    assert_eq!(slide(&again), slide(&cleared));
}

/// A picture is moved and resized by the op a shape is, and the detector
/// reads the result as exactly that: the two children of the picture's own
/// `a:xfrm` rewritten, nothing unexplained. Everything else the `p:pic`
/// holds -- above all the `p:blipFill` and the relationship id that says
/// WHICH image it is -- comes through byte for byte, and the shape beside
/// it is not touched.
#[test]
fn a_picture_is_moved_and_resized_and_keeps_its_image() {
    let original = pic_fixture_pkg();
    let target = shape_target(2);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeTransformEdit {
            off: Some((111, 222)),
            ext: Some((3333, 4444)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a picture takes a transform");

    let slide = |pkg: &[u8]| {
        let limits = OpcLimits::default();
        let inventory = read_inventory(pkg, &limits).expect("a readable package");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
            .expect("the slide part");
        let bytes = read_member_bytes(pkg, entry, &limits)
            .expect("the slide member")
            .bytes;
        String::from_utf8(bytes).expect("utf-8 xml")
    };
    let xml = slide(&edited);
    assert!(
        xml.contains(r#"<p:spPr><a:xfrm><a:off x="111" y="222"/><a:ext cx="3333" cy="4444"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr></p:pic>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="Photo"/><p:cNvPicPr preferRelativeResize="0"/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId3"><a:alphaModFix/></a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>"#),
        "the picture keeps its image and its identity: {xml}"
    );
    assert!(
        xml.contains(r#"<a:off x="1" y="2"/><a:ext cx="3" cy="4"/>"#),
        "the bystander is where it was: {xml}"
    );

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeOffsetSet, EditOpKind::ShapeExtentSet],
    )
    .expect("detect_losses must succeed");
    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(!summary.explained.is_empty());
}

/// A table is moved and resized by the op a shape is: its `p:xfrm` is
/// rewritten, the table itself -- grid, rows, cells, text -- comes through
/// byte for byte, the shape beside it is untouched, and the detector reads
/// the result as exactly the transform and nothing else.
#[test]
fn a_table_frame_is_moved_and_resized_and_keeps_its_table() {
    let original = frame_fixture_pkg();
    let target = shape_target(2);
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeTransformEdit {
            off: Some((111, 222)),
            ext: Some((5000000, 3000000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a table frame takes a transform");

    let limits = OpcLimits::default();
    let inventory = read_inventory(&edited, &limits).expect("a readable package");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("the slide part");
    let xml = String::from_utf8(
        read_member_bytes(&edited, entry, &limits)
            .expect("the slide")
            .bytes,
    )
    .expect("utf-8 xml");
    assert!(
        xml.contains(r#"<p:xfrm><a:off x="111" y="222"/><a:ext cx="5000000" cy="3000000"/></p:xfrm><a:graphic>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid><a:gridCol w="3886200"/><a:gridCol w="3886200"/></a:tblGrid><a:tr h="1466667"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Col 1</a:t>"#),
        "the table itself is untouched: {xml}"
    );
    assert!(
        xml.contains(r#"<a:off x="1" y="2"/><a:ext cx="3" cy="4"/>"#),
        "the bystander: {xml}"
    );

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeOffsetSet, EditOpKind::ShapeExtentSet],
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
    let edited = set_run_text_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        0,
        "Goodbye",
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
    let edited = set_run_text_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        0,
        "New",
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
/// doc comment, "Text-content comparison" section) — this proves the
/// span-based compare handles that split correctly (still exactly one
/// explained `TextChanged` row, not a spurious element-count finding).
#[test]
fn run_text_set_with_escaped_characters_is_still_explained_as_one_text_change() {
    let original = run_fixture_pkg();
    let target = run_target(8, 0);
    let edited = set_run_text_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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

    let step1 = set_run_text_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        0,
        "Goodbye",
    )
    .expect("text edit must succeed");
    let step2 = set_run_style_and_reserialize(
        &step1,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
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
        target.shape_id().expect("test target always names a shape"),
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
/// transaction, not two separate edits) — but `applied_ops` claims only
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
        target.shape_id().expect("test target always names a shape"),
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
/// as unexplained — the "every other part must stay byte-identical" half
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
        target.shape_id().expect("test target always names a shape"),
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

// ============================================================================
// p:spPr-slot and paragraph-alignment op coverage
// ============================================================================
//
// Four more write primitives gain a typed delta contract here:
// set_shape_fill / set_shape_line / set_shape_shadow /
// set_paragraph_alignment (EditOpKind::ShapeFillSet, ShapeLineColorSet,
// ShapeLineWidthSet, ShapeShadowSet, ParagraphAlignSet). Same two-part
// shape as every block above: a per-scenario "clean" test (the real edit is
// FULLY explained by its own claimed op, nothing left over) and an
// adversarial test (a delta the claimed op's contract does NOT cover is
// caught, not waved through). The adversarial half is the load-bearing one
// -- a contract that explains everything explains nothing.

// -------------------------------------------------- shape fill, clean tests

#[test]
fn shape_fill_set_fresh_solid_insert_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(2);
    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeFillEdit::Solid {
            rgb_hex: "FF8800".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFillSet],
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
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "val" && value == "FF8800"
        )),
        "the fresh a:srgbClr@val must be decomposed into its OWN explained \
         row, not hidden inside the coarse element-insert row: {:?}",
        summary.explained
    );
}

#[test]
fn shape_fill_set_solid_replacing_solid_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeFillEdit::Solid {
            rgb_hex: "445566".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFillSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "val" && before == "112233" && after == "445566"
        )),
        "expected the srgbClr@val change among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_fill_set_solid_replacing_no_fill_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(4);
    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeFillEdit::Solid {
            rgb_hex: "00FF00".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFillSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:noFill")),
        "the replaced a:noFill's own removal must be explained: {:?}",
        summary.explained
    );
}

#[test]
fn shape_fill_set_no_fill_replacing_solid_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(3);
    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeFillEdit::None,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFillSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:noFill")),
        "expected the explicit a:noFill insertion among explained rows: {:?}",
        summary.explained
    );
}

// -------------------------------------------------- shape line, clean tests

#[test]
fn shape_line_color_set_fresh_ln_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(5);
    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeLineEdit {
            rgb_hex: Some("123456".to_string()),
            width_emu: None,
            ..Default::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeLineColorSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:ln")),
        "expected a fresh a:ln insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_line_width_set_fresh_ln_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(5);
    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(19_050),
            ..Default::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeLineWidthSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "w" && value == "19050"
        )),
        "expected the fresh a:ln@w among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_line_color_and_width_replacing_an_existing_ln_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(6);
    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeLineEdit {
            rgb_hex: Some("AABBCC".to_string()),
            width_emu: Some(25_400),
            ..Default::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeLineColorSet, EditOpKind::ShapeLineWidthSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "w" && before == "12700" && after == "25400"
        )),
        "expected the a:ln@w change among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "val" && before == "445566" && after == "AABBCC"
        )),
        "expected the nested a:srgbClr@val change among explained rows: {:?}",
        summary.explained
    );
}

// ------------------------------------------------ shape shadow, clean tests

#[test]
fn shape_shadow_set_fresh_effect_lst_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(7);
    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        Some(shadow("102030", 63_500)),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeShadowSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:outerShdw")),
        "expected the fresh a:outerShdw insertion among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "blurRad" && value == "63500"
        )),
        "every attribute of the fresh subtree must be decomposed and \
         explained on its own merits: {:?}",
        summary.explained
    );
}

#[test]
fn shape_shadow_set_replacing_an_existing_shadow_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(8);
    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        Some(shadow("FFEEDD", 99_000)),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeShadowSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "blurRad" && before == "10" && after == "99000"
        )),
        "expected the a:outerShdw@blurRad change among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "val" && before == "40000" && after == "55000"
        )),
        "expected the nested a:alpha@val change among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_shadow_removal_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(8);
    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        None,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeShadowSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:effectLst")),
        "expected the whole a:effectLst removal among explained rows: {:?}",
        summary.explained
    );
}

// ------------------------------------------- paragraph alignment, clean tests

#[test]
fn paragraph_align_set_fresh_ppr_is_explained() {
    let original = sppr_fixture_pkg();
    let target = para_target(11, 0);
    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        Some(AlignKind::Center),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphAlignSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "algn" && value == "ctr"
        )),
        "expected the fresh a:pPr@algn among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn paragraph_align_set_on_an_existing_ppr_is_explained() {
    let original = sppr_fixture_pkg();
    let target = para_target(12, 0);
    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        Some(AlignKind::Right),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphAlignSet],
    )
    .expect("detect_losses must succeed");

    // `@lvl="1"` sits on the same a:pPr and is NOT part of this op's
    // contract -- an empty `unexplained` here is also the assertion that
    // the primitive passed it through untouched, since any change to it
    // would land in `unexplained` with nothing to claim it.
    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, before, after }
                if attr == "algn" && before == "ctr" && after == "r"
        )),
        "expected the a:pPr@algn change among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn paragraph_align_removal_is_explained() {
    let original = sppr_fixture_pkg();
    let target = para_target(12, 0);
    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        None,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphAlignSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeRemoved { attr, value } if attr == "algn" && value == "ctr"
        )),
        "expected the a:pPr@algn removal among explained rows: {:?}",
        summary.explained
    );
}

// ------------------------------------------------------- adversarial tests
//
// The load-bearing half. Each of these produces a genuinely real "after"
// package (real edit.rs calls, no hand-tampering except where explicitly
// noted) and then claims LESS than, or something OTHER than, what actually
// happened -- the detector must catch the difference.

/// The `a:ln` counterpart of
/// `detects_an_unclaimed_offset_bundled_into_the_same_fresh_xfrm_as_a_claimed_rotation`.
/// ONE real `set_shape_line_and_reserialize` call against a shape with no
/// prior `a:ln` sets BOTH fields, so both land inside the same
/// freshly-inserted `<a:ln>` element -- but `applied_ops` claims only
/// `ShapeLineWidthSet`. The shared `fresh_ln` clause legitimately explains
/// the element's own creation; the COLOR subtree nested inside it must
/// still be caught, or `fresh_ln` would be a blanket amnesty for anything
/// riding along inside a new `a:ln`.
#[test]
fn detects_an_unclaimed_line_color_bundled_into_the_same_fresh_ln_as_a_claimed_width() {
    let original = sppr_fixture_pkg();
    let target = shape_target(5);
    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeLineEdit {
            rgb_hex: Some("C0FFEE".to_string()),
            width_emu: Some(19_050),
            ..Default::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeLineWidthSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary.unexplained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "val" && value == "C0FFEE"
        )),
        "the unclaimed line COLOR bundled into the same fresh a:ln as the \
         claimed width must be caught as unexplained: {:?}",
        summary.unexplained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, .. } if attr == "w"
        )),
        "the claimed width must still be explained on its own merits: {:?}",
        summary.explained
    );
}

/// The mirror image of the test above: same single real call, but now only
/// `ShapeLineColorSet` is claimed, so the `@w` attribute riding along on
/// the same fresh `<a:ln>` is the undeclared one.
#[test]
fn detects_an_unclaimed_line_width_bundled_into_the_same_fresh_ln_as_a_claimed_color() {
    let original = sppr_fixture_pkg();
    let target = shape_target(5);
    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeLineEdit {
            rgb_hex: Some("C0FFEE".to_string()),
            width_emu: Some(19_050),
            ..Default::default()
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeLineColorSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary.unexplained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "w" && value == "19050"
        )),
        "the unclaimed line WIDTH bundled into the same fresh a:ln as the \
         claimed color must be caught as unexplained: {:?}",
        summary.unexplained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "val" && value == "C0FFEE"
        )),
        "the claimed color must still be explained on its own merits: {:?}",
        summary.explained
    );
}

/// **A sibling effect SURVIVES a shadow edit** -- and this test used to
/// assert the opposite, which is the point worth recording.
///
/// `set_shape_shadow_and_reserialize` used to rebuild `a:effectLst`
/// from the one `ShadowWrite` it was given, so writing a shadow onto a
/// shape that already carried an `a:glow`, an `a:reflection` or an
/// `a:softEdge` DELETED it. That was documented, and this test pinned
/// it from the detector's side: the vanished `a:glow` had to be
/// reported as unexplained rather than laundered into `explained`
/// alongside the shadow the caller did ask for. The detector was
/// right; the emitter was not.
///
/// It no longer happens. `crate::emit::render_effect_lst_bytes` carries
/// every effect the edit does not name across verbatim, so a shadow
/// edit against shape `id=9`'s pre-existing `a:glow` leaves it exactly
/// where it was -- which means there is no `ElementRemoved` to detect
/// and no loss to report. Asserted both ways round, because "the delta
/// is absent" and "the contract absorbed it" look identical from the
/// `unexplained` list alone.
#[test]
fn a_sibling_effect_survives_a_shadow_edit() {
    let original = sppr_fixture_pkg();
    let target = shape_target(9);
    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        Some(shadow("000000", 50_800)),
    )
    .expect("edit must succeed");

    // The glow is still in the slide, checked in the XML rather than
    // inferred from an empty delta list. (The package is deflated, so
    // a substring search over the .pptx bytes would prove nothing.)
    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_xml = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;
    let slide_xml = String::from_utf8_lossy(&slide_xml);
    // Scoped to THIS shape: the fixture has several shadowed shapes, so
    // a document-wide search would compare the glow against some other
    // shape's `a:outerShdw` and prove nothing.
    let from = slide_xml
        .find(r#"name="ShadowWithGlow""#)
        .expect("the fixture's glow-bearing shape");
    let sp = &slide_xml[from..from + slide_xml[from..].find("</p:sp>").expect("its end")];
    assert!(
        sp.contains("<a:glow"),
        "the pre-existing a:glow must survive a shadow edit:
{sp}"
    );
    // And in ECMA's own order: CT_EffectList runs glow before outerShdw.
    let glow = sp.find("<a:glow").expect("a:glow");
    let shdw = sp.find("<a:outerShdw").expect("a:outerShdw");
    assert!(
        glow < shdw,
        "a:glow must precede a:outerShdw:
{sp}"
    );

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeShadowSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary
            .unexplained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:glow")),
        "nothing removed the a:glow, so nothing should report it: {:?}",
        summary.unexplained
    );
    // And the contract did not quietly absorb it either -- `a:glow` is
    // not in `ShapeShadowSet`'s clauses, so had it moved it would have
    // landed in `unexplained`, not `explained`.
    assert!(
        !summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:glow")),
        "the shadow contract must not cover a:glow at all: {:?}",
        summary.explained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:outerShdw")),
        "the requested shadow itself must still be explained: {:?}",
        summary.explained
    );
}

/// Two real `set_shape_fill_and_reserialize` calls (target `id=2`, then
/// bystander `id=10`), but `applied_ops`/`target` claim only the first.
/// The bystander's own fill change has EXACTLY the same tag/attribute shape
/// as the claimed one -- only the tree LOCATION differs, which is precisely
/// what path anchoring exists to tell apart.
#[test]
fn detects_an_unclaimed_bystander_shape_fill_as_unexplained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(2);
    let bystander = shape_id(10);

    let step1 = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        ShapeFillEdit::Solid {
            rgb_hex: "111111".to_string(),
        },
    )
    .expect("edit target shape must succeed");
    let step2 = set_shape_fill_and_reserialize(
        &step1,
        SLIDE_PART,
        bystander,
        ShapeFillEdit::Solid {
            rgb_hex: "222222".to_string(),
        },
    )
    .expect("edit bystander shape must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeFillSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary.unexplained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeChanged { attr, after, .. } if attr == "val" && after == "222222"
        )),
        "the bystander shape's own unclaimed fill change must be caught: {:?}",
        summary.unexplained
    );
    assert!(
        summary.explained.iter().any(|r| matches!(
            &r.kind,
            DeltaKind::AttributeAdded { attr, value } if attr == "val" && value == "111111"
        )),
        "the claimed target shape's own legitimate fill must still be \
         explained: {:?}",
        summary.explained
    );
}

/// Two real `set_paragraph_alignment_and_reserialize` calls against shape
/// `id=13`'s two paragraphs, claiming only paragraph 0. The second
/// paragraph's `a:pPr@algn` is byte-shape-identical to the first's; only
/// the `a:p#1`-vs-`a:p#0` breadcrumb separates them, which is the whole
/// reason [`EditTarget::Paragraph`] resolves to the `a:p` element itself.
#[test]
fn detects_an_unclaimed_second_paragraph_alignment_as_unexplained() {
    let original = sppr_fixture_pkg();
    let target = para_target(13, 0);

    let step1 = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        Some(AlignKind::Center),
    )
    .expect("align paragraph 0 must succeed");
    let step2 = set_paragraph_alignment_and_reserialize(
        &step1,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        1,
        Some(AlignKind::Right),
    )
    .expect("align paragraph 1 must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphAlignSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary.unexplained.iter().any(|r| r.path.contains("a:p#1")
            && matches!(
                &r.kind,
                DeltaKind::AttributeAdded { attr, value } if attr == "algn" && value == "r"
            )),
        "the SECOND paragraph's own unclaimed alignment must be caught, and \
         must be identified as a:p#1: {:?}",
        summary.unexplained
    );
    assert!(
        summary.explained.iter().any(|r| r.path.contains("a:p#0")
            && matches!(
                &r.kind,
                DeltaKind::AttributeAdded { attr, value } if attr == "algn" && value == "ctr"
            )),
        "the claimed first paragraph's own alignment must still be \
         explained: {:?}",
        summary.explained
    );
}

/// Cross-slot discrimination: a real shadow edit, claimed as every OTHER
/// shape-level `p:spPr` op this detector knows. All four claims share the
/// same `EditTarget::Shape` and the same `p:spPr#0` path prefix, so nothing
/// but the per-slot path formulas can tell them apart -- if any of them
/// matched loosely on "some element was inserted under p:spPr", this would
/// report clean.
#[test]
fn a_shadow_edit_is_not_explained_by_fill_line_or_transform_claims() {
    let original = sppr_fixture_pkg();
    let target = shape_target(7);
    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        Some(shadow("ABCDEF", 12_700)),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[
            EditOpKind::ShapeFillSet,
            EditOpKind::ShapeLineColorSet,
            EditOpKind::ShapeLineWidthSet,
            EditOpKind::ShapeOffsetSet,
        ],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary
            .unexplained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:effectLst")),
        "a shadow edit must NOT be explained by fill/line/transform claims \
         against the same p:spPr: {:?}",
        summary.unexplained
    );
    assert!(
        summary.explained.is_empty(),
        "no delta of a shadow edit should be explained by any of those four \
         wrong claims: {:?}",
        summary.explained
    );
}

// ------------------------------------- paragraph bullet, clean tests
//
// EditOpKind::ParagraphBulletSet -- Gaps.md 5.3's own "list-level primitive"
// candidate: crate::edit::set_paragraph_bullet_and_reserialize rejects an
// unparseable pre-existing a:pPr exactly like set_paragraph_alignment_and_reserialize
// does (EditError::ParagraphBulletHasUnparseableProperties), and its own
// bullet-choice write surface is a closed, three-tag vocabulary -- see
// EditOpKind::ParagraphBulletSet's own doc comment.

#[test]
fn paragraph_bullet_set_fresh_ppr_is_explained() {
    let original = sppr_fixture_pkg();
    let target = para_target(14, 0);
    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphBulletSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:pPr")),
        "expected the fresh a:pPr insertion among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:buChar")),
        "expected the nested a:buChar insertion among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn paragraph_bullet_set_replacing_a_different_kind_is_explained() {
    let original = sppr_fixture_pkg();
    let target = para_target(15, 0);
    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        ParagraphBulletEdit::AutoNum {
            scheme: "arabicPeriod".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphBulletSet],
    )
    .expect("detect_losses must succeed");

    // `@lvl="1"` sits on the same a:pPr and is NOT part of this op's
    // contract -- an empty `unexplained` here is also the assertion that
    // the primitive passed it through untouched, the same property
    // `paragraph_align_set_on_an_existing_ppr_is_explained` already
    // establishes one level up.
    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:buChar")),
        "expected the old a:buChar removal among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:buAutoNum")),
        "expected the new a:buAutoNum insertion among explained rows: {:?}",
        summary.explained
    );
}

// ------------------------------------- delete-primitive, clean tests
//
// EditOpKind::RunDeleted/ParagraphDeleted/ShapeDeleted -- this crate's first
// DELETE-shaped ops. Each test below deletes the LAST occurrence of its own
// tag among its siblings -- the one positionally-sound case these contracts
// cover, see each variant's own doc comment for why a middle-of-list
// deletion is NOT claimed to be covered.

#[test]
fn run_deleted_is_explained() {
    let original = run_fixture_pkg();
    let target = para_target(12, 0);
    let edited = delete_run_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        1,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunDeleted],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:r")),
        "expected the removed a:r among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn paragraph_deleted_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(13);
    let edited = delete_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        1,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphDeleted],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:p")),
        "expected the removed a:p among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn shape_deleted_is_explained() {
    let original = run_fixture_pkg();
    let target = shape_target(12);
    let edited = delete_shape_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ShapeDeleted],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "p:sp")),
        "expected the removed p:sp among explained rows: {:?}",
        summary.explained
    );
}

// ------------------------------------- delete-primitive, adversarial tests

/// A REAL `delete_run_and_reserialize` call against a paragraph whose OWN
/// deleted run was NOT its own tag's last occurrence -- the positional
/// boundary [`EditOpKind::RunDeleted`]'s own doc comment states honestly.
/// Deleting the FIRST of two runs ("First"/"Second") leaves survivor
/// "Second" reindexed to `a:r#0`, which [`align_children`]'s own tag-only
/// signature pairs against the ORIGINAL "First" `a:r#0` instead of
/// recognizing a clean removal -- this must show up as unexplained content
/// churn, not a falsely-clean report, proving this contract does not
/// over-claim positions it cannot actually verify.
#[test]
fn run_deleted_from_the_middle_of_a_same_tag_run_is_not_falsely_clean() {
    let original = run_fixture_pkg();
    let target = para_target(12, 0);
    let edited = delete_run_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        0,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunDeleted],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a middle-of-list run deletion must NOT be reported clean by this \
         contract -- its own doc comment states this boundary honestly: {:?}",
        summary.unexplained
    );
}

// ------------------------------------------------------ insert-primitive tests
//
// EditOpKind::ParagraphInserted / EditOpKind::RunInserted / EditOpKind::
// SlideBackgroundSet -- this round's own three additions. See each
// variant's own doc comment in `src/loss.rs` for the full contract this
// exercises.

#[test]
fn paragraph_inserted_trailing_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(13); // "TwoParas": "One", "Two"
    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        2,
        "Three".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphInserted { at_index: 2 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:p")),
        "expected the inserted a:p among explained rows: {:?}",
        summary.explained
    );
}

/// The INSERT-side mirror of
/// `run_deleted_from_the_middle_of_a_same_tag_run_is_not_falsely_clean`,
/// with the OPPOSITE outcome: a REAL `insert_paragraph_and_reserialize`
/// call splicing into the MIDDLE of "TwoParas" (`at_index: 1`, between
/// "One" and "Two") shifts the survivor "Two" from `a:p#1` to `a:p#2`,
/// which [`align_children`]'s own tag-only signature alone would pair
/// against the fresh paragraph instead of recognizing a clean insertion --
/// but [`detect_losses`]'s own middle-splice-position precheck
/// (`locate_spliced_child_by_position` in `src/loss.rs`) now bypasses
/// [`align_children`] for this one element entirely, the same "virtual
/// splice, byte-compare the remainder" technique
/// [`EditOpKind::ShapeDuplicated`]/[`EditOpKind::ShapesUngrouped`] already
/// use, generalized from identity-based to position-based location. This
/// is the positive half of the proof pair; see
/// `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`
/// just below for the negative half (a genuine second, unclaimed edit to
/// the shifted "Two" sibling must still NOT be silently absorbed).
#[test]
fn paragraph_inserted_in_the_middle_is_explained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(13);
    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        1,
        "Middle".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphInserted { at_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:p")),
        "expected the inserted a:p among explained rows: {:?}",
        summary.explained
    );
}

/// The negative half of the proof pair just above: a REAL, completely
/// uncontrived compound edit -- `insert_paragraph_and_reserialize` splices
/// "Middle" into "TwoParas" at `at_index: 1` (between "One" and "Two",
/// shifting "Two" from `a:p#1` to `a:p#2`), then a SECOND, genuinely real
/// `set_run_text_and_reserialize` call retexts that SAME shifted "Two"
/// paragraph's own run -- but `applied_ops` claims only the
/// `ParagraphInserted` op, never the second edit. If the middle-splice
/// precheck's own soundness came from merely trusting the claimed
/// `at_index` (position-name luck) rather than actually byte-comparing the
/// remainder, this unclaimed change to the SHIFTED same-tag sibling would
/// be silently absorbed into "the insertion's own claimed shape" and
/// wrongly reported clean. It is not: removing the AFTER-tree's own
/// `a:p#1` (the real fresh "Middle" paragraph) does not reproduce the
/// BEFORE-tree's own paragraph list byte-for-byte once "Two" itself has
/// also changed, so `locate_spliced_child_by_position` fails and this
/// precheck does not fire at all -- the ordinary, still `align_children`-
/// limited walk is the one that (correctly) cannot cleanly explain this,
/// and its own honest "unexplained" answer is exactly what proves the
/// byte-exact remainder check, not luck, is load-bearing here.
#[test]
fn detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained() {
    let original = sppr_fixture_pkg();
    let shape = shape_target(13)
        .shape_id()
        .expect("test target always names a shape");

    let step1 =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape, 1, "Middle".to_string())
            .expect("insert must succeed");
    // "Two" is now paragraph index 2 (shifted by the insertion above) --
    // an UNCLAIMED second edit to that shifted same-tag sibling.
    let step2 = set_run_text_and_reserialize(&step1, SLIDE_PART, shape, 2, 0, "Two-edited")
        .expect("text edit must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(shape_target(13)),
        &[EditOpKind::ParagraphInserted { at_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "an unclaimed text change to the SHIFTED same-tag sibling must not be silently \
         absorbed by the middle-splice-position precheck's own byte-exact remainder \
         check -- this is what proves that check is sound, not merely lucky about the \
         claimed at_index: {:?}",
        summary.unexplained
    );
}

/// A REAL middle-position `insert_paragraph_and_reserialize` call (so the
/// byte-exact remainder congruence genuinely holds -- nothing OTHER than
/// the fresh paragraph itself changed), but the fresh paragraph's own run
/// is then hand-corrupted to additionally carry an `a:rPr` --
/// `synthesize_new_paragraph_xml` never authors one at all
/// ([`EditOpKind::ParagraphInserted`]'s own doc comment: "No attributes
/// are ever authored on any of the three fresh elements"). Proves the
/// middle-splice-position precheck's own SECOND gate -- validating the
/// fresh subtree's own content against [`EditOpKind::ParagraphInserted`]'s
/// existing `contract_covers` arm, unchanged, the same validation
/// `paragraph_inserted_trailing_is_explained` already relies on -- is
/// independently load-bearing: the remainder-byte check alone cannot
/// catch this (the remainder truly is untouched), only the content-shape
/// gate can.
#[test]
fn detects_unexpected_content_on_a_middle_inserted_paragraph_as_unexplained() {
    let original = sppr_fixture_pkg();
    let shape = shape_target(13)
        .shape_id()
        .expect("test target always names a shape");
    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape, 1, "Middle".to_string())
            .expect("insert must succeed");

    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_bytes = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;

    // The fresh run now carries an empty `a:rPr` (emit::synthesize_new_run_xml).
    // The corruption below replaces it with `<a:rPr b="1"/>`, so what this test
    // proves has sharpened rather than weakened: the detector's new allowance is
    // for an inserted `a:rPr` ELEMENT, not for arbitrary attributes on it, and
    // the bold attribute must still come back unexplained.
    let needle = b"<a:r><a:rPr/><a:t>Middle</a:t></a:r>";
    let pos = slide_bytes
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("the fresh paragraph's own fixed a:r/a:t shape must be present verbatim");
    let mut corrupted_slide = slide_bytes[..pos].to_vec();
    corrupted_slide.extend_from_slice(b"<a:r><a:rPr b=\"1\"/><a:t>Middle</a:t></a:r>");
    corrupted_slide.extend_from_slice(&slide_bytes[pos + needle.len()..]);
    assert_ne!(
        corrupted_slide, slide_bytes,
        "the corruption must actually change something"
    );

    // corrupt_a_different_member matches RAW zip member names (no leading
    // slash), unlike SLIDE_PART's own normalized (leading-slash) form --
    // strip it, the same raw form the other real call site in this file
    // (`corrupt_a_different_member(&edited, "ppt/presentation.xml", ...)`)
    // already uses.
    let corrupted = corrupt_a_different_member(
        &edited,
        SLIDE_PART.trim_start_matches('/'),
        &corrupted_slide,
    );

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(shape_target(13)),
        &[EditOpKind::ParagraphInserted { at_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "an unclaimed a:rPr on the middle-inserted paragraph's own run must not be \
         silently explained by the middle-splice-position precheck's own content-shape \
         validation gate: {:?}",
        summary.unexplained
    );
}

/// A REAL trailing `insert_paragraph_and_reserialize` call (`at_index: 2`)
/// claimed against the WRONG `at_index` (`1`) -- proves this contract's
/// own `#k`-pinned path anchoring actually discriminates on the payload
/// value, not merely on the op's own variant tag.
#[test]
fn detects_a_wrong_at_index_claim_for_paragraph_inserted_as_unexplained() {
    let original = sppr_fixture_pkg();
    let target = shape_target(13);
    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        2,
        "Three".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::ParagraphInserted { at_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a claimed at_index that does not match the real splice position \
         must not explain the real delta: {:?}",
        summary.unexplained
    );
}

#[test]
fn run_inserted_trailing_is_explained() {
    let original = run_fixture_pkg();
    let target = para_target(12, 0); // "TwoRuns": "First", "Second"
    let edited = insert_run_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        2,
        "Third".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunInserted { at_run_index: 2 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:r")),
        "expected the inserted a:r among explained rows: {:?}",
        summary.explained
    );
}

/// A REAL trailing `insert_run_and_reserialize` call (`at_run_index: 2`)
/// claimed against the WRONG `at_run_index` (`0`) -- the run-level
/// counterpart of
/// `detects_a_wrong_at_index_claim_for_paragraph_inserted_as_unexplained`.
#[test]
fn detects_a_wrong_at_run_index_claim_for_run_inserted_as_unexplained() {
    let original = run_fixture_pkg();
    let target = para_target(12, 0);
    let edited = insert_run_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        2,
        "Third".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunInserted { at_run_index: 0 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a claimed at_run_index that does not match the real splice \
         position must not explain the real delta: {:?}",
        summary.unexplained
    );
}

/// The run-level counterpart of `paragraph_inserted_in_the_middle_is_explained`:
/// a REAL `insert_run_and_reserialize` call splicing into the MIDDLE of
/// "TwoRuns" (`at_run_index: 1`, between "First" and "Second") shifts the
/// survivor "Second" from `a:r#1` to `a:r#2` -- closed by the identical
/// `locate_spliced_child_by_position` precheck one tree level down (a
/// target PARAGRAPH's own direct children, not a target SHAPE's own
/// `p:txBody` children).
#[test]
fn run_inserted_in_the_middle_is_explained() {
    let original = run_fixture_pkg();
    let target = para_target(12, 0); // "TwoRuns": "First", "Second"
    let edited = insert_run_and_reserialize(
        &original,
        SLIDE_PART,
        target.shape_id().expect("test target always names a shape"),
        0,
        1,
        "Middle".to_string(),
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(target),
        &[EditOpKind::RunInserted { at_run_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:r")),
        "expected the inserted a:r among explained rows: {:?}",
        summary.explained
    );
}

/// The run-level counterpart of
/// `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`:
/// a REAL, completely uncontrived compound edit -- `insert_run_and_reserialize`
/// splices "Middle" into "TwoRuns" at `at_run_index: 1` (shifting "Second"
/// from `a:r#1` to `a:r#2`), then a SECOND, genuinely real
/// `set_run_text_and_reserialize` call retexts that SAME shifted "Second"
/// run -- but `applied_ops` claims only the `RunInserted` op. Proves the
/// run-level precheck's own soundness likewise comes from the byte-exact
/// remainder check, not from merely trusting the claimed `at_run_index`.
#[test]
fn detects_an_unclaimed_shifted_sibling_run_edit_alongside_a_middle_run_insert_as_unexplained() {
    let original = run_fixture_pkg();
    let shape = para_target(12, 0)
        .shape_id()
        .expect("test target always names a shape");

    let step1 =
        insert_run_and_reserialize(&original, SLIDE_PART, shape, 0, 1, "Middle".to_string())
            .expect("insert must succeed");
    // "Second" is now run index 2 (shifted by the insertion above) -- an
    // UNCLAIMED second edit to that shifted same-tag sibling.
    let step2 = set_run_text_and_reserialize(&step1, SLIDE_PART, shape, 0, 2, "Second-edited")
        .expect("text edit must succeed");

    let summary = detect_losses(
        &original,
        &step2,
        SLIDE_PART,
        Some(para_target(12, 0)),
        &[EditOpKind::RunInserted { at_run_index: 1 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "an unclaimed text change to the SHIFTED same-tag sibling run must not be \
         silently absorbed by the middle-splice-position precheck's own byte-exact \
         remainder check: {:?}",
        summary.unexplained
    );
}

#[test]
fn slide_background_set_fresh_solid_insert_is_explained() {
    let original = run_fixture_pkg(); // no p:bg at all, every existing fixture
    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "336699".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::SlideBackgroundSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "p:bg")),
        "expected the inserted p:bg among explained rows: {:?}",
        summary.explained
    );
}

#[test]
fn slide_background_set_none_fresh_insert_is_explained() {
    let original = run_fixture_pkg();
    let edited =
        set_slide_background_and_reserialize(&original, SLIDE_PART, SlideBackgroundEdit::None)
            .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::SlideBackgroundSet],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:noFill")),
        "expected the inserted a:noFill among explained rows: {:?}",
        summary.explained
    );
}

/// A slide whose `p:bg/p:bgPr` already carries `a:gradFill` -- a fill
/// choice [`EditOpKind::SlideBackgroundSet`]'s own contract does NOT
/// recognize as a removable tag ([`is_replaceable_fill_choice_tag`]'s own
/// doc comment; `set_slide_background_and_reserialize` has no rejection
/// guard for it, unlike `set_shape_fill_and_reserialize`, so it silently
/// overwrites it). This must show up as unexplained -- the honest
/// "deliberately NOT covered" case [`EditOpKind::SlideBackgroundSet`]'s
/// own doc comment states, the background-level counterpart of
/// `detects_a_wholesale_discarded_sibling_effect_as_unexplained`.
#[test]
fn detects_an_unsupported_pre_existing_bg_fill_removal_as_unexplained() {
    const SLIDE_BG_GRAD_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst></a:gradFill></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;
    let original = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_BG_GRAD_XML),
    ]);

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "112233".to_string(),
        },
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::SlideBackgroundSet],
    )
    .expect("detect_losses must succeed");

    assert!(
        summary
            .unexplained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementRemoved { tag } if tag == "a:gradFill")),
        "the discarded a:gradFill must be reported unexplained, not silently \
         absorbed: {:?}",
        summary.unexplained
    );
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "a:solidFill")),
        "the fresh a:solidFill must still be explained: {:?}",
        summary.explained
    );
}

// ------------------------------------------------- add-shape/add-title tests
//
// EditOpKind::ShapeInserted / EditOpKind::TitlePlaceholderInserted --
// closing the "no PRE-EXISTING identity to anchor against" obstacle for
// `add_shape_and_reserialize`/`add_title_and_reserialize`'s own fresh-insert
// branch. See each variant's own doc comment in `src/loss.rs` for the full
// contract this exercises.

/// A layout carrying its own title placeholder, `cNvPr id="2"`, no `idx`
/// attribute -- the same fixture shape
/// `crates/xenon-model/tests/edit.rs`'s own `TITLE_SLIDE_LAYOUT_XML`
/// already establishes for `add_title_and_reserialize`'s own tests,
/// duplicated here per this file's own top-of-file "duplicating this small,
/// already-proven... scaffolding" convention.
const TITLE_LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="457200"/><a:ext cx="10363200" cy="1143000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;

/// A slide with NO shapes at all -- `at_sp_index: 0` is the simplest
/// possible fresh-`p:sp` case for [`EditOpKind::TitlePlaceholderInserted`].
const SLIDE_NO_SHAPES_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;

/// `ppt/slides/_rels/slide1.xml.rels`: slide 1's own `slideLayout`
/// relationship, pointing at `ppt/slideLayouts/slideLayout1.xml` -- mirrors
/// `crates/xenon-model/tests/edit.rs`'s own `SLIDE1_RELS_TO_LAYOUT1_XML`.
const SLIDE1_RELS_TO_LAYOUT1_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#;

/// Like [`CT_XML`], plus an `Override` for
/// `ppt/slideLayouts/slideLayout1.xml`'s own real content type -- needed
/// because `Package::open`'s own role/content-type cross-check rejects
/// [`CT_XML`]'s blanket `Default Extension="xml"` for a part that is the
/// NAVIGABLE TARGET of a `slideLayout`-typed relationship (mirrors
/// `crates/xenon-model/tests/edit.rs`'s own `CT_XML_WITH_SLIDE_LAYOUT` doc
/// comment).
const CT_XML_WITH_SLIDE_LAYOUT: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
</Types>"#;

/// Like `run_fixture_pkg`/`sppr_fixture_pkg`, but with a slide-layout
/// relationship chain attached -- `add_title_and_reserialize` is the one
/// entry point this file's own tests exercise that needs it.
fn title_layout_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML_WITH_SLIDE_LAYOUT),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_NO_SHAPES_XML),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            SLIDE1_RELS_TO_LAYOUT1_XML,
        ),
        ("ppt/slideLayouts/slideLayout1.xml", TITLE_LAYOUT_XML),
    ])
}

/// **Positive path.** `run_fixture_pkg()`'s own slide carries 11 top-level
/// `p:sp` shapes (`cNvPr id="2"..="12"`, checked by direct count before
/// writing this, not assumed) -- `add_shape_and_reserialize` always
/// appends, so `at_sp_index: 11` is the correct pin.
#[test]
fn shape_inserted_trailing_is_explained() {
    let original = run_fixture_pkg();
    let spec = NewShapeSpec {
        kind: NewShapeKind::TextBox,
        off: (100, 200),
        ext: (300, 400),
        text: Some("Fresh Shape".to_string()),
        name: None,
    };
    let (edited, _new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, spec).expect("add_shape must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapeInserted { at_sp_index: 11 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "p:sp")),
        "expected the inserted p:sp among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary.explained.iter().any(
            |r| matches!(&r.kind, DeltaKind::TextChanged { after, .. } if after == "Fresh Shape")
        ),
        "expected the fresh a:t's own text among explained rows: {:?}",
        summary.explained
    );
}

/// A REAL trailing `add_shape_and_reserialize` call (the true pre-existing
/// `p:sp` count is 11) claimed against the WRONG `at_sp_index` (`0`) --
/// proves this contract's own `#k`-pinned path anchoring actually
/// discriminates on the payload value, the shape-insertion counterpart of
/// `detects_a_wrong_at_index_claim_for_paragraph_inserted_as_unexplained`.
#[test]
fn detects_a_wrong_at_sp_index_claim_for_shape_inserted_as_unexplained() {
    let original = run_fixture_pkg();
    let spec = NewShapeSpec {
        kind: NewShapeKind::Rectangle,
        off: (0, 0),
        ext: (1, 1),
        text: None,
        name: None,
    };
    let (edited, _new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, spec).expect("add_shape must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapeInserted { at_sp_index: 0 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a claimed at_sp_index that does not match the real pre-existing p:sp \
         count must not explain the real delta: {:?}",
        summary.unexplained
    );
}

/// **Positive path.** `title_layout_fixture_pkg()`'s own slide carries NO
/// pre-existing shapes at all, so `at_sp_index: 0` pins the fresh title
/// placeholder correctly.
#[test]
fn title_placeholder_inserted_trailing_is_explained() {
    let original = title_layout_fixture_pkg();
    let (edited, _shape_id) =
        add_title_and_reserialize(&original, SLIDE_PART, "Fresh Title".to_string())
            .expect("layout has a title placeholder; slide has none yet -- must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::TitlePlaceholderInserted { at_sp_index: 0 }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
    assert!(
        summary
            .explained
            .iter()
            .any(|r| matches!(&r.kind, DeltaKind::ElementInserted { tag } if tag == "p:ph")),
        "expected the inserted p:ph among explained rows: {:?}",
        summary.explained
    );
    assert!(
        summary.explained.iter().any(
            |r| matches!(&r.kind, DeltaKind::TextChanged { after, .. } if after == "Fresh Title")
        ),
        "expected the fresh a:t's own text among explained rows: {:?}",
        summary.explained
    );
}

/// A REAL trailing `add_title_and_reserialize` call (the true pre-existing
/// `p:sp` count is 0) claimed against the WRONG `at_sp_index` (`3`) -- the
/// title-placeholder counterpart of
/// `detects_a_wrong_at_sp_index_claim_for_shape_inserted_as_unexplained`.
#[test]
fn detects_a_wrong_at_sp_index_claim_for_title_placeholder_inserted_as_unexplained() {
    let original = title_layout_fixture_pkg();
    let (edited, _shape_id) =
        add_title_and_reserialize(&original, SLIDE_PART, "Fresh Title".to_string())
            .expect("layout has a title placeholder; slide has none yet -- must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::TitlePlaceholderInserted { at_sp_index: 3 }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a claimed at_sp_index that does not match the real pre-existing p:sp \
         count must not explain the real delta: {:?}",
        summary.unexplained
    );
}

// --------------------------------------------------- EditOpKind::ShapesReordered
//
// crate::edit::reorder_shape_z_order_and_reserialize -- see that variant's
// own doc comment in `src/loss.rs` for the full "byte-span multiset
// equality, not align_children" soundness argument these two tests
// exercise against real, executed calls.

/// **Positive path.** A REAL `reorder_shape_z_order_and_reserialize` call
/// (`Second` swaps forward past `Third`, `[First,Second,Third] ->
/// [First,Third,Second]`) against `zorder_fixture_pkg`'s own three
/// distinct-text siblings must be reported fully clean -- no false loss --
/// by [`EditOpKind::ShapesReordered`] alone. Without the multiset bypass,
/// `align_children`'s own tag-only `ChildSig` would instead pair `Second`
/// (before, index 1) against `Third` (after, index 1) as "the same element,
/// content changed" (both `p:sp`), manufacturing spurious
/// `AttributeChanged`/`TextChanged` deltas no existing contract would
/// explain -- this test's own clean `unexplained` is the proof that never
/// happens.
#[test]
fn shapes_reordered_is_explained_with_no_false_loss() {
    let original = zorder_fixture_pkg();
    let edited = reorder_shape_z_order_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id(102),
        ZOrderMove::Forward,
    )
    .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(shape_target(102)),
        &[EditOpKind::ShapesReordered {
            shape_id: shape_id(102),
        }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
}

/// **Negative path -- proves the multiset check does not over-forgive.** The
/// SAME real reorder as the positive test above, but with ONE byte then
/// hand-corrupted inside `Third`'s own reordered content afterward --
/// simulating an undetected concurrent edit landing on one of the reordered
/// siblings. The corruption is applied to the part's OWN decompressed
/// bytes (`read_member_bytes`, so it survives regardless of `touched_part`'s
/// compression method) and re-packaged with the test's own `build_zip`
/// (Stored, so no compression round-trip can mask a single-byte change).
/// Because the corrupted sibling's own outer byte span no longer matches
/// ANY span on the before-side, `container_children_multiset_equal` must
/// fail, `detect_losses` must NOT suppress that container's own children,
/// and the corruption must surface as a real, unexplained loss.
#[test]
fn shapes_reordered_with_corrupted_content_still_reports_loss() {
    let original = zorder_fixture_pkg();
    let edited = reorder_shape_z_order_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id(102),
        ZOrderMove::Forward,
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_bytes = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;

    let marker = b"Third";
    let marker_off = slide_bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("the reordered slide must still carry Third's own marker text");
    let mut corrupted_slide = slide_bytes.clone();
    corrupted_slide[marker_off] = b'X'; // "Third" -> "Xhird": one byte, same length
    assert_ne!(
        corrupted_slide, slide_bytes,
        "the corruption must actually change something"
    );

    let corrupted = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", &corrupted_slide),
    ]);

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(shape_target(102)),
        &[EditOpKind::ShapesReordered {
            shape_id: shape_id(102),
        }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a hand-corrupted byte inside a reordered sibling's own content must \
         NOT be silently forgiven by the multiset check: {:?}",
        summary.unexplained
    );
}

// ----------------------------------------------------- EditOpKind::ShapesGrouped
//
// crate::edit::group_shapes_and_reserialize -- see that variant's own doc
// comment in `src/loss.rs` for the full two-level, "unwrap the new group"
// byte-span multiset argument these two tests exercise against real,
// executed calls. Reuses `zorder_fixture_pkg`'s own three distinct-text
// top-level shapes (`101`/`102`/`103`) for the same reason
// `shapes_reordered_is_explained_with_no_false_loss` does: distinct marker
// text makes "which exact shape landed where" unambiguous to verify.

/// **Positive path.** A REAL `group_shapes_and_reserialize` call grouping
/// `First` (101) and `Third` (103), leaving `Second` (102) an untouched
/// top-level bystander, must be reported fully clean -- no false loss -- by
/// [`EditOpKind::ShapesGrouped`] alone. Without the two-level multiset
/// bypass, `align_children`'s own tag-only `ChildSig` would instead pair
/// the fresh `p:grpSp` insertion and the two `p:sp` removals against
/// whatever `p:spTree`'s own naive LCS backtrack happens to land on,
/// manufacturing spurious deltas no existing contract would explain --
/// this test's own clean `unexplained` is the proof that never happens.
#[test]
fn shapes_grouped_is_explained_with_no_false_loss() {
    let original = groupable_fixture_pkg();
    let (edited, group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[shape_id(101), shape_id(103)])
            .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapesGrouped {
            shape_ids: vec![shape_id(101), shape_id(103)],
            group_id,
        }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
}

/// **Negative path -- proves the two-level multiset check does not
/// over-forgive.** The SAME real group as the positive test above, but with
/// ONE byte then hand-corrupted inside `Third`'s own relocated content
/// afterward -- simulating an undetected concurrent edit landing on one of
/// the grouped shapes, now living inside the fresh `p:grpSp`. The
/// corruption is applied to the part's OWN decompressed bytes
/// (`read_member_bytes`, so it survives regardless of `touched_part`'s
/// compression method) and re-packaged with the test's own `build_zip`
/// (Stored, so no compression round-trip can mask a single-byte change).
/// Because the corrupted child's own outer byte span no longer matches ANY
/// span on the before-side,
/// `container_children_multiset_equal_with_group_unwrapped` must fail,
/// `detect_losses` must NOT suppress `p:spTree`'s own children, and the
/// corruption must surface as a real, unexplained loss.
#[test]
fn shapes_grouped_with_corrupted_content_still_reports_loss() {
    let original = groupable_fixture_pkg();
    let (edited, group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[shape_id(101), shape_id(103)])
            .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_bytes = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;

    let marker = b"Third";
    let marker_off = slide_bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("the grouped slide must still carry Third's own marker text");
    let mut corrupted_slide = slide_bytes.clone();
    corrupted_slide[marker_off] = b'X'; // "Third" -> "Xhird": one byte, same length
    assert_ne!(
        corrupted_slide, slide_bytes,
        "the corruption must actually change something"
    );

    let corrupted = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", &corrupted_slide),
    ]);

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapesGrouped {
            shape_ids: vec![shape_id(101), shape_id(103)],
            group_id,
        }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a hand-corrupted byte inside a grouped shape's own relocated content \
         must NOT be silently forgiven by the multiset check: {:?}",
        summary.unexplained
    );
}

// --------------------------------------------------- EditOpKind::ShapesUngrouped
//
// crate::edit::ungroup_shapes_and_reserialize -- see that variant's own doc
// comment in `src/loss.rs` for the full "positional splice-congruence, not
// a byte-span multiset" soundness argument these two tests exercise against
// real, executed calls.

/// A top-level bystander (`TopSibling`, `id=2`), plus a real, unrotated,
/// uniformly-scaled `p:grpSp` (`id=10`, the SAME `off`/`ext`/`chOff`/
/// `chExt` numbers `crates/xenon-model/tests/edit.rs`'s own
/// `UNGROUP_SLIDE_XML` already establishes as exact-dividing -- reused
/// here for the identical reason, no rounding ambiguity in this fixture's
/// own chosen numbers) containing TWO children of two DIFFERENT
/// [`crate::tree::ShapeNode`] kinds: `ChildA` (`id=11`, a plain `p:sp`,
/// exercising [`EditOpKind::ShapesUngrouped`]'s own `p:spPr`-wrapped
/// `a:xfrm` branch) and `NestedGroup` (`id=13`, a `p:grpSp` in its own
/// right, carrying an explicit `rot="2700000"` on its own `p:grpSpPr/a:xfrm`
/// -- ungroup never touches `rot`/`flipH`/`flipV` at all, so this value must
/// survive byte-for-byte, and the negative test below corrupts exactly this
/// byte -- exercising the `p:grpSpPr`-wrapped `a:xfrm` branch). `NestedGroup`
/// itself carries one further child (`NestedChild`, `id=14`) with its own
/// small `a:xfrm`, entirely untouched by dissolving the OUTER group
/// (`crate::emit::emit_group_child_with_rewritten_xfrm`'s own `Group` arm:
/// a nested group's own children are copied verbatim) -- proving the
/// positional-pairing precheck correctly descends two levels deep without
/// manufacturing spurious deltas out of content that never changed.
const UNGROUP_LOSS_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TopSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>TopSibling</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="TestGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="100000" y="200000"/><a:ext cx="400000" cy="300000"/><a:chOff x="0" y="0"/><a:chExt cx="800000" cy="600000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="ChildA"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="200000" cy="150000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ChildA</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="13" name="NestedGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="2700000"><a:off x="400000" y="0"/><a:ext cx="400000" cy="600000"/><a:chOff x="0" y="0"/><a:chExt cx="400000" cy="600000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="14" name="NestedChild"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>NestedChild</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn ungroup_loss_fixture_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", UNGROUP_LOSS_XML),
    ])
}

/// **Positive path.** A REAL `ungroup_shapes_and_reserialize` call
/// dissolving `TestGroup` (`id=10`) -- promoting `ChildA` (a plain `p:sp`)
/// and `NestedGroup` (a `p:grpSp` in its own right) to top-level `p:spTree`
/// children, `TopSibling` left an untouched bystander -- must be reported
/// fully clean -- no false loss -- by [`EditOpKind::ShapesUngrouped`] alone.
/// Without the positional-splice-congruence precheck, `align_children`'s
/// own tag-only `ChildSig` would instead pair the `p:grpSp` removal and the
/// `p:sp`/`p:grpSp` insertions against whatever its own naive LCS backtrack
/// happens to land on, manufacturing spurious deltas no existing contract
/// would explain -- this test's own clean `unexplained` is the proof that
/// never happens, AND that the real `a:off`/`a:ext` rewrites on both
/// promoted children are correctly explained rather than merely suppressed.
#[test]
fn shapes_ungrouped_is_explained_with_no_false_loss() {
    let original = ungroup_loss_fixture_pkg();
    let edited = ungroup_shapes_and_reserialize(&original, SLIDE_PART, shape_id(10))
        .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapesUngrouped {
            group_id: shape_id(10),
            child_ids: vec![shape_id(11), shape_id(13)],
        }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
}

/// **Negative path -- proves the positional-splice-congruence check does
/// not over-forgive.** The SAME real ungroup as the positive test above,
/// but with the promoted `NestedGroup`'s own `p:grpSpPr/a:xfrm@rot`
/// hand-corrupted afterward (`"2700000"` -> `"9700000"`, one digit) --
/// simulating an undetected concurrent edit that rotated the nested group
/// further. `ungroup_shapes_and_reserialize` never touches `rot`/`flipH`/
/// `flipV` at all (only `a:off`/`a:ext`), so this byte must survive
/// byte-for-byte through a real ungroup -- landing squarely on content
/// [`EditOpKind::ShapesUngrouped`]'s own xfrm-only per-child contract
/// deliberately does not cover. The corruption is applied to the part's OWN
/// decompressed bytes (`read_member_bytes`, so it survives regardless of
/// `touched_part`'s compression method) and re-packaged with the test's own
/// `build_zip` (Stored, so no compression round-trip can mask a single-byte
/// change). Because one of the per-pair deltas this precheck collects (the
/// `rot` attribute change) does not conform to
/// `ungroup_child_delta_conforms`'s own narrow contract, the WHOLE op's own
/// contribution must be aborted -- no suppression, nothing pre-explained --
/// and the corruption must surface as a real, unexplained loss.
#[test]
fn shapes_ungrouped_with_corrupted_content_still_reports_loss() {
    let original = ungroup_loss_fixture_pkg();
    let edited = ungroup_shapes_and_reserialize(&original, SLIDE_PART, shape_id(10))
        .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_bytes = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;

    let marker = br#"rot="2700000""#;
    let marker_off = slide_bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("the ungrouped slide must still carry NestedGroup's own rot byte-for-byte");
    let mut corrupted_slide = slide_bytes.clone();
    corrupted_slide[marker_off + 5] = b'9'; // rot="2700000" -> rot="9700000"
    assert_ne!(
        corrupted_slide, slide_bytes,
        "the corruption must actually change something"
    );

    let corrupted = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", &corrupted_slide),
    ]);

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(EditTarget::Part),
        &[EditOpKind::ShapesUngrouped {
            group_id: shape_id(10),
            child_ids: vec![shape_id(11), shape_id(13)],
        }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a hand-corrupted byte inside a promoted nested group's own a:rot \
         must NOT be silently forgiven by the xfrm-only contract: {:?}",
        summary.unexplained
    );
}

// ---------------------------------------------------- EditOpKind::ShapeDuplicated
//
// crate::edit::duplicate_shape_and_reserialize -- see that variant's own doc
// comment in `src/loss.rs` for the full "pair the clone against the
// original directly by identity, no align_children guesswork" soundness
// argument these two tests exercise against real, executed calls. Reuses
// `zorder_fixture_pkg`'s own three distinct-text top-level shapes for the
// same reason `shapes_reordered_is_explained_with_no_false_loss` does:
// distinct marker text makes "which exact sibling is the fresh clone, which
// three are the untouched originals" unambiguous to verify byte-for-byte.

/// **Positive path.** A REAL `duplicate_shape_and_reserialize` call cloning
/// `Second` (`id=102`) -- `First`/`Third` left untouched bystanders, the
/// fresh clone landing between `Second` and `Third` -- must be reported
/// fully clean -- no false loss -- by [`EditOpKind::ShapeDuplicated`] alone.
/// Without the "pair by identity" precheck, `align_children`'s own tag-only
/// `ChildSig` would instead have to guess which of the now-FOUR same-tag
/// `p:sp` siblings is the fresh clone and which three are the untouched
/// originals, manufacturing spurious deltas no existing contract would
/// explain -- this test's own clean `unexplained` is the proof that never
/// happens, AND that `Third`'s own real position shift (it slides one slot
/// over to make room) is correctly recognized as content-preserving rather
/// than a content change.
#[test]
fn shape_duplicated_is_explained_with_no_false_loss() {
    let original = zorder_fixture_pkg();
    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, shape_id(102))
        .expect("edit must succeed");

    let summary = detect_losses(
        &original,
        &edited,
        SLIDE_PART,
        Some(shape_target(102)),
        &[EditOpKind::ShapeDuplicated {
            original_id: shape_id(102),
            new_id,
        }],
    )
    .expect("detect_losses must succeed");

    assert!(summary.unexplained.is_empty(), "{:?}", summary.unexplained);
}

/// **Negative path -- proves the "pair by identity" check does not
/// over-forgive.** The SAME real duplicate as the positive test above, but
/// with ONE byte then hand-corrupted inside `Third`'s own UNTOUCHED content
/// afterward -- simulating an undetected concurrent edit landing on a
/// bystander sibling the duplicate never touches. The corruption is applied
/// to the part's OWN decompressed bytes (`read_member_bytes`, so it
/// survives regardless of `touched_part`'s compression method) and
/// re-packaged with the test's own `build_zip` (Stored, so no compression
/// round-trip can mask a single-byte change). Because `Third`'s own outer
/// byte span no longer matches its own before-side span, the "remainder
/// must equal the before-list, byte-for-byte" reconstruction check must
/// fail, `detect_losses` must NOT suppress the container's own children,
/// and the corruption must surface as a real, unexplained loss.
#[test]
fn shape_duplicated_with_corrupted_content_still_reports_loss() {
    let original = zorder_fixture_pkg();
    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, shape_id(102))
        .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let inv = read_inventory(&edited, &opc_limits).expect("edited bytes must parse as OPC");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part must be present in the edited package");
    let slide_bytes = read_member_bytes(&edited, entry, &opc_limits)
        .expect("slide member must read")
        .bytes;

    let marker = b"Third";
    let marker_off = slide_bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("the duplicated slide must still carry Third's own marker text");
    let mut corrupted_slide = slide_bytes.clone();
    corrupted_slide[marker_off] = b'X'; // "Third" -> "Xhird": one byte, same length
    assert_ne!(
        corrupted_slide, slide_bytes,
        "the corruption must actually change something"
    );

    let corrupted = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", &corrupted_slide),
    ]);

    let summary = detect_losses(
        &original,
        &corrupted,
        SLIDE_PART,
        Some(shape_target(102)),
        &[EditOpKind::ShapeDuplicated {
            original_id: shape_id(102),
            new_id,
        }],
    )
    .expect("detect_losses must succeed");

    assert!(
        !summary.unexplained.is_empty(),
        "a hand-corrupted byte inside an untouched bystander sibling must \
         NOT be silently forgiven by the duplicate's own identity-paired \
         check: {:?}",
        summary.unexplained
    );
}
