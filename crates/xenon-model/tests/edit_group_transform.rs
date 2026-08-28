//! `set_shape_transform_and_reserialize` targeting a `p:grpSp` ITSELF.
//!
//! **The gap this pins closed.** Before the slice that added
//! `edit::find_transform_container_mut`, this op could only address a
//! `p:sp`/`p:cxnSp`: its lookup returned `&mut Shape`, so it recursed
//! THROUGH a `p:grpSp` to reach a shape inside one but never matched the
//! group node itself. That made a group *diagnosable but not mutable*, an
//! asymmetry with real consequences rather than a theoretical one:
//!
//! - `xenon_layout::geometry::resolve_shape_rects` emits a `ResolvedRect`
//!   for the group itself (`id: g.id`), so `xenon_verify`'s own
//!   `detect_off_slide` can and does report an off-slide diagnostic against
//!   a group,
//! - that diagnostic carries a `move_shape` hint with exact `dx`/`dy`,
//! - `xenon_core`'s `find_shape_by_hex` resolved the group's id fine, so
//!   `Engine::apply_transaction`'s DM-REQ-17 target pre-validation passed,
//! - and then the edit underneath failed `EditError::ShapeNotFound`.
//!
//! The engine was emitting an actionable-looking hint its own public
//! mutation API could not act on. Found by running the viewer against a
//! real 28-slide deck, where it also meant one unaddressable group rejected
//! an entire 20-op atomic batch.
//!
//! **The property that could have broken silently, and is asserted here.**
//! A group's `a:xfrm` is `CT_GroupTransform2D` and carries
//! `a:chOff`/`a:chExt` -- the child-coordinate-space mapping a shape's
//! `CT_Transform2D` never has. Children are positioned RELATIVE to that
//! mapping, so a move that rewrote or dropped it would strand or rescale
//! every child. `emit::emit_xfrm` already preserved those two verbatim
//! (written defensively for adversarial `p:spPr` input; that same path is
//! the expected case for a group), and `group_move_preserves_child_space_
//! and_children_verbatim` below is what keeps it that way.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{set_shape_transform_and_reserialize, ShapeTransformEdit};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeNode;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ------------------------------------------------------- synthetic fixture

/// Same hand-built Stored-entry ZIP pattern `tests/edit.rs` and
/// `tests/edit_xfrm_attr_overwrite.rs` already establish, duplicated here
/// rather than shared so this file needs no `tests/common` module -- the
/// convention those files state for themselves.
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

/// One `p:grpSp` (`id="2"`) carrying a real `CT_GroupTransform2D`: `a:off`
/// AND `a:ext` AND the `a:chOff`/`a:chExt` child-space pair, with one
/// ordinary `p:sp` child (`id="3"`) that authors its own `a:xfrm` in the
/// group's child coordinate space.
const SLIDE_GROUP_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="Group 1"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1000" y="2000"/><a:ext cx="3000" cy="4000"/><a:chOff x="55" y="66"/><a:chExt cx="777" cy="888"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="3" name="Child"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="60" y="70"/><a:ext cx="100" cy="110"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

fn group_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_GROUP_XML),
    ])
}

/// The group's own derived `ObjectId`, read back through the real lift path
/// rather than hand-computed -- the same identity `resolve_shape_rects` and
/// `detect_off_slide` would report a diagnostic against.
fn group_id(pptx_bytes: &[u8]) -> ObjectId {
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("fixture opens");
    let part = package.part(SLIDE_PART).expect("slide part present");
    let tree = RawTree::parse(part.bytes(), &XmlLimits::default()).expect("parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
        .expect("lift")
        .expect("shape-bearing");
    lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Group(g) => Some(g.id),
            _ => None,
        })
        .expect("fixture has a top-level p:grpSp")
}

fn slide_xml(pptx_bytes: &[u8]) -> String {
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    assert!(
        package.diagnostics().is_empty(),
        "unexpected package-open diagnostics: {:?}",
        package.diagnostics()
    );
    let part = package.part(SLIDE_PART).expect("slide part present");
    String::from_utf8(part.bytes().to_vec()).expect("slide part is UTF-8")
}

// ------------------------------------------------------------------ tests

/// **The regression this file exists for**: moving a `p:grpSp` used to fail
/// `EditError::ShapeNotFound` outright, because the edit lookup could not
/// match a group node.
#[test]
fn a_group_can_be_moved_by_its_own_object_id() {
    let before = group_pkg();
    let gid = group_id(&before);

    let after = set_shape_transform_and_reserialize(
        &before,
        SLIDE_PART,
        gid,
        ShapeTransformEdit {
            off: Some((9100, 9200)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a group must be addressable by set_shape_transform");

    let xml = slide_xml(&after);
    assert!(
        xml.contains(r#"<a:off x="9100" y="9200"/>"#),
        "the group's own a:off must be rewritten: {xml}"
    );
    assert!(
        !xml.contains(r#"<a:off x="1000" y="2000"/>"#),
        "the group's prior a:off must be gone: {xml}"
    );
}

/// **The property that could have broken silently.** `a:chOff`/`a:chExt`
/// are the child-coordinate mapping; children are placed relative to them,
/// so rewriting or dropping either would strand or rescale every child.
/// The group's `a:ext` and the child's own untouched `a:xfrm` must also
/// survive verbatim -- a move changes position only.
#[test]
fn group_move_preserves_child_space_and_children_verbatim() {
    let before = group_pkg();
    let gid = group_id(&before);

    let after = set_shape_transform_and_reserialize(
        &before,
        SLIDE_PART,
        gid,
        ShapeTransformEdit {
            off: Some((9100, 9200)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("group move");

    let xml = slide_xml(&after);
    assert!(
        xml.contains(r#"<a:chOff x="55" y="66"/>"#),
        "a:chOff must survive a group move byte-for-byte: {xml}"
    );
    assert!(
        xml.contains(r#"<a:chExt cx="777" cy="888"/>"#),
        "a:chExt must survive a group move byte-for-byte: {xml}"
    );
    assert!(
        xml.contains(r#"<a:ext cx="3000" cy="4000"/>"#),
        "a move must not touch the group's own a:ext: {xml}"
    );
    assert!(
        xml.contains(r#"<a:off x="60" y="70"/><a:ext cx="100" cy="110"/>"#),
        "the child's own xfrm must be untouched -- it travels with the \
         group via chOff/chExt, it is not individually rewritten: {xml}"
    );
}

/// A shape nested INSIDE a group must still be individually addressable --
/// the pre-existing reach-through behaviour this change extended, not
/// replaced. Guards against the widened lookup accidentally matching the
/// enclosing group when the caller named a child.
#[test]
fn a_shape_inside_a_group_is_still_addressable_individually() {
    let before = group_pkg();
    let package = Package::open(&before, &OpcLimits::default(), &XmlLimits::default())
        .expect("fixture opens");
    let part = package.part(SLIDE_PART).expect("slide part");
    let tree = RawTree::parse(part.bytes(), &XmlLimits::default()).expect("parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
        .expect("lift")
        .expect("shape-bearing");
    let child_id = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Group(g) => g.children.iter().find_map(|c| match c {
                ShapeNode::Shape(s) => Some(s.id),
                _ => None,
            }),
            _ => None,
        })
        .expect("fixture group has a p:sp child");

    let after = set_shape_transform_and_reserialize(
        &before,
        SLIDE_PART,
        child_id,
        ShapeTransformEdit {
            off: Some((4242, 4343)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a shape inside a group is still addressable");

    let xml = slide_xml(&after);
    assert!(
        xml.contains(r#"<a:off x="4242" y="4343"/>"#),
        "the CHILD's a:off must be rewritten: {xml}"
    );
    assert!(
        xml.contains(r#"<a:off x="1000" y="2000"/>"#),
        "the enclosing group's own a:off must be untouched when the caller \
         named the child: {xml}"
    );
}
