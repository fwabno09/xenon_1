//! Regression coverage for a real test-coverage gap found by adversarial
//! verification of the `a:xfrm` `rot`/`flipH`/`flipV` attribute-edit
//! primitive (`xenon_model::edit::set_shape_transform_and_reserialize`,
//! `xenon_model::emit::{build_xfrm_start_tag, push_xfrm_touched_attrs}`):
//! every existing test that edits one of these three attributes on an
//! ALREADY-EXISTING `a:xfrm` element only ever touches an attribute that
//! was previously ABSENT (defaulting to `0`/`false` per ECMA-376) --
//! `round_trip_shape_transform_sets_rotation_alone_on_an_already_authored_xfrm`
//! in `crates/xenon-model/tests/edit.rs`, despite its name, edits shape
//! `id="2"` whose `a:xfrm` has no `rot` attribute at all before the edit.
//! The one fixture shape that DOES start with a real, non-default,
//! already-authored `rot`/`flipH` (`id="8"`, `rot="600000" flipH="true"`)
//! is only ever used to prove those two attributes stay BYTE-IDENTICAL
//! while a DIFFERENT, previously-absent attribute (`flipV`) is touched --
//! never to prove that editing `rot`/`flipH` ITSELF, when it already carries
//! a real value, actually overwrites that value rather than silently
//! keeping it. This file closes that gap for all three attributes
//! independently: each test below starts from a shape whose `a:xfrm`
//! already authors a real, non-default value for the ONE attribute under
//! test, edits that exact attribute to a DIFFERENT real value, and checks
//! both the model-level resolved value (via the engine's own real read
//! path, not a special-cased check of this writer's own output) AND the
//! raw edited-part bytes -- the new value must be present and the OLD
//! value must be gone, not merely "some value resolves."
//!
//! Deliberately a standalone file (not an addition to
//! `crates/xenon-model/tests/edit.rs`) so this coverage lands without
//! touching `crates/xenon-model/src/{edit.rs,emit.rs}` or
//! `crates/xenon-model/tests/edit.rs`, all three of which already carry
//! unrelated, independently in-flight changes (`p:grpSp` edit-reach
//! extension) as of when this file was added.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{set_shape_transform_and_reserialize, ShapeTransformEdit};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{ShapeNode, Xfrm};
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ------------------------------------------------------- synthetic fixture

/// The smallest-package-that-opens hand-built ZIP pattern this crate's own
/// `tests/package_read.rs` and `tests/edit.rs` already establish (Stored,
/// method 0 -- compression method is irrelevant to what's under test here).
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

/// Three shapes, each already authoring a real, non-default value for
/// EXACTLY ONE of `rot`/`flipH`/`flipV`, plus real `a:off`/`a:ext` (used to
/// prove those two stay byte-identical across the attribute-only edit):
/// `id="2"` `rot="600000"` (10 degrees) with `flipH`/`flipV` both absent
/// (default `false`); `id="3"` `flipH="1"` with `rot`/`flipV` at their
/// defaults; `id="4"` `flipV="1"` with `rot`/`flipH` at their defaults.
const SLIDE_XFRM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="RotAuthored"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="600000"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="FlipHAuthored"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm flipH="1"><a:off x="50" y="60"/><a:ext cx="70" cy="80"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="FlipVAuthored"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm flipV="1"><a:off x="90" y="100"/><a:ext cx="110" cy="120"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_xfrm_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XFRM_XML),
    ])
}

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

/// Every part other than `edited_part` must be byte-identical between
/// `before` and `after` -- same check `tests/edit.rs`'s own
/// `assert_only_named_part_changed` performs, duplicated here rather than
/// shared so this file needs no `tests/common` module.
fn assert_only_named_part_changed(before: &[u8], after: &[u8], edited_part: &str) {
    let limits = OpcLimits::default();
    let before_inv = read_inventory(before, &limits).expect("read_inventory(before)");
    let after_inv = read_inventory(after, &limits).expect("read_inventory(after)");
    assert_eq!(
        before_inv.members.len(),
        after_inv.members.len(),
        "member count must not change"
    );
    for (b, a) in before_inv.members.iter().zip(after_inv.members.iter()) {
        assert_eq!(b.name_raw, a.name_raw, "member order/name must not change");
        if b.part_name().as_deref() == Some(edited_part) {
            continue; // the one part we intentionally changed
        }
        assert_eq!(b.method, a.method, "{:?}: method changed", b.part_name());
        assert_eq!(b.crc32, a.crc32, "{:?}: crc32 changed", b.part_name());
        let b_raw = read_member_raw_bytes(before, b, &limits).expect("raw bytes (before)");
        let a_raw = read_member_raw_bytes(after, a, &limits).expect("raw bytes (after)");
        assert_eq!(
            b_raw.bytes,
            a_raw.bytes,
            "{:?}: compressed bytes changed",
            b.part_name()
        );
    }
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`) -- the same oracle
/// `tests/edit.rs`'s own `resolve_shape_xfrm_via_engine` uses -- and return
/// the target shape's freshly-lifted [`Xfrm`].
fn resolve_shape_xfrm_via_engine(pptx_bytes: &[u8], part_name: &str, shape_id: ObjectId) -> Xfrm {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("edited bytes must open");
    assert!(
        package.diagnostics().is_empty(),
        "unexpected package-open diagnostics: {:?}",
        package.diagnostics()
    );
    let part = package.part(part_name).expect("part present");
    let tree = RawTree::parse(part.bytes(), &xml_limits).expect("part parses as XML");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, part_name, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("part must still be shape-bearing after the edit");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.id == shape_id => Some(s),
            _ => None,
        })
        .expect("target shape still present after the edit");
    shape
        .sp_pr
        .as_ref()
        .expect("shape still has p:spPr")
        .xfrm
        .clone()
        .expect("shape still has a:xfrm")
}

fn edited_part_str(pptx_bytes: &[u8]) -> String {
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let bytes = package.part(SLIDE_PART).expect("part present").bytes();
    String::from_utf8_lossy(bytes).into_owned()
}

// ------------------------------------------------------------- rot overwrite

#[test]
fn round_trip_overwrites_an_already_authored_nonzero_rotation_with_a_different_value() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    // Fixture precondition, checked live: this shape really does already
    // author a real (non-default, non-zero) rot before the edit.
    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert_eq!(before.rot_60kdeg, 600_000, "fixture precondition");

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(21_000_000), // 350 degrees -- unrelated to 600_000
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(
        xfrm.rot_60kdeg, 21_000_000,
        "rotation must resolve to the NEW value, not silently keep the old \
         authored 600_000 -- this is the exact 'touched-but-already-authored \
         attribute silently keeps its old value' bug class"
    );
    assert!(!xfrm.flip_h && !xfrm.flip_v, "untouched, must stay default");
    assert_eq!(xfrm.off_emu().x, 10, "off must resolve unchanged");
    assert_eq!(xfrm.ext_emu().cx, 30, "ext must resolve unchanged");

    let part_str = edited_part_str(&edited);
    assert!(
        part_str.contains(r#"rot="21000000""#),
        "the new rot value must appear in the edited part's raw bytes -- got: {part_str}"
    );
    assert!(
        !part_str.contains(r#"rot="600000""#),
        "the OLD rot value must no longer appear anywhere in the edited part -- got: {part_str}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// ---------------------------------------------------------- flipH overwrite

#[test]
fn round_trip_overwrites_an_already_authored_true_flip_h_with_false() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert!(before.flip_h, "fixture precondition");

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            flip_h: Some(false),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(
        !xfrm.flip_h,
        "flipH must resolve to the NEW value (false), not silently keep the \
         old authored true"
    );
    assert_eq!(xfrm.rot_60kdeg, 0, "untouched, must stay default");
    assert!(!xfrm.flip_v, "untouched, must stay default");
    assert_eq!(xfrm.off_emu().x, 50, "off must resolve unchanged");
    assert_eq!(xfrm.ext_emu().cx, 70, "ext must resolve unchanged");

    let part_str = edited_part_str(&edited);
    assert!(
        part_str.contains(r#"flipH="0""#),
        "the new flipH value must appear in the edited part's raw bytes -- got: {part_str}"
    );
    assert!(
        !part_str.contains(r#"flipH="1""#),
        "the OLD flipH value must no longer appear anywhere in the edited part -- got: {part_str}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// ---------------------------------------------------------- flipV overwrite

#[test]
fn round_trip_overwrites_an_already_authored_true_flip_v_with_false() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert!(before.flip_v, "fixture precondition");

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            flip_v: Some(false),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(
        !xfrm.flip_v,
        "flipV must resolve to the NEW value (false), not silently keep the \
         old authored true"
    );
    assert_eq!(xfrm.rot_60kdeg, 0, "untouched, must stay default");
    assert!(!xfrm.flip_h, "untouched, must stay default");
    assert_eq!(xfrm.off_emu().x, 90, "off must resolve unchanged");
    assert_eq!(xfrm.ext_emu().cx, 110, "ext must resolve unchanged");

    let part_str = edited_part_str(&edited);
    assert!(
        part_str.contains(r#"flipV="0""#),
        "the new flipV value must appear in the edited part's raw bytes -- got: {part_str}"
    );
    assert!(
        !part_str.contains(r#"flipV="1""#),
        "the OLD flipV value must no longer appear anywhere in the edited part -- got: {part_str}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// --------------------------------------------- combined: two already-authored

/// The adversarially trickiest combination: rot AND flipH both already
/// authored to real non-default values on the SAME `a:xfrm`, one edit call
/// overwrites rot alone -- flipH's own already-authored value must survive
/// byte-for-byte (proving `build_xfrm_start_tag`'s per-attribute touched/
/// untouched branching doesn't cross-contaminate) while rot's own
/// already-authored value must be genuinely replaced.
#[test]
fn round_trip_overwrites_rot_alone_leaving_an_already_authored_flip_h_byte_identical() {
    const SLIDE_BOTH_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Both"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="600000" flipH="1"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:spTree></p:cSld></p:sld>"#;

    let original = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_BOTH_XML),
    ]);
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert_eq!(before.rot_60kdeg, 600_000, "fixture precondition");
    assert!(before.flip_h, "fixture precondition");

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(3_000_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.rot_60kdeg, 3_000_000, "rot must be overwritten");
    assert!(
        xfrm.flip_h,
        "flipH must resolve completely unchanged (still true) -- an \
         untouched sibling attribute must never be perturbed by a rot-only edit"
    );

    let part_str = edited_part_str(&edited);
    assert!(part_str.contains(r#"rot="3000000""#), "got: {part_str}");
    assert!(!part_str.contains(r#"rot="600000""#), "got: {part_str}");
    assert!(
        part_str.contains(r#"flipH="1""#),
        "flipH's own already-authored value must survive byte-for-byte -- got: {part_str}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}
