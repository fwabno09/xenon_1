//! Op set 0.20's two additions at the model layer: `add_shape` can make a
//! straight line (a `p:cxnSp`), and a shape can be copied onto another
//! slide. The exact markup each writes, what each refuses, and that the
//! loss detector explains exactly these changes and nothing beside them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    add_shape_and_reserialize_recording, copy_shape_to_part_and_reserialize_recording,
    duplicate_shape_and_reserialize_recording, EditError, NewShapeKind, NewShapeSpec,
};
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};

/// A stored (uncompressed) ZIP, so a test can build a package from
/// literal XML -- the same helper every test file in this directory
/// carries its own copy of.
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        let name_len = u16::try_from(name.len()).expect("short name");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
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
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&[0u8; 8]);
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    let count = u16::try_from(members.len()).expect("few members");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#;

const PRESENTATION_XML: &[u8] =
    br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

const SLIDE_1: &str = "/ppt/slides/slide1.xml";
const SLIDE_2: &str = "/ppt/slides/slide2.xml";

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn slide(root_extra: &str, shapes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld {NS}{root_extra}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

fn sp(id: u32, name: &str, inner: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="300" cy="400"/></a:xfrm>{inner}</p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" b="1"/><a:t>Carried</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn cxn(id: u32) -> String {
    format!(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="Line"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm flipV="1"><a:off x="1" y="2"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="9525"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:tailEnd type="triangle"/></a:ln></p:spPr></p:cxnSp>"#
    )
}

fn pic(id: u32) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

fn two_slides(first: &str, second: &str) -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", first.as_bytes()),
        ("ppt/slides/slide2.xml", second.as_bytes()),
    ])
}

fn part_xml(package: &[u8], part: &str) -> String {
    let limits = OpcLimits::default();
    let inv = read_inventory(package, &limits).expect("package parses");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part))
        .expect("part exists");
    String::from_utf8(read_member_bytes(package, entry, &limits).expect("reads").bytes)
        .expect("utf-8")
}

fn explained(before: &[u8], after: &[u8], part: &str, op: EditOpKind) -> bool {
    detect_losses(before, after, part, Some(EditTarget::Part), &[op])
        .expect("detect_losses runs")
        .is_clean()
}

fn line_spec(ext: (i64, i64)) -> NewShapeSpec {
    NewShapeSpec {
        kind: NewShapeKind::Line,
        off: (1000, 2000),
        ext,
        text: None,
        name: None,
    }
}

// --------------------------------------------------------------- a line

/// A line is a connector with a pen, named the way PowerPoint names one,
/// appended last -- and the detector accounts for every part of it.
#[test]
fn a_new_line_is_a_connector_with_a_pen() {
    let original = two_slides(&slide("", &[sp(2, "Box", ""), cxn(3)].concat()), &slide("", ""));
    let (edited, id, changes) =
        add_shape_and_reserialize_recording(&original, SLIDE_1, line_spec((5000, 0)))
            .expect("a flat line is a real line");

    let xml = part_xml(&edited, SLIDE_1);
    let expected = concat!(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="4" name="Straight Connector 4"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>"#,
        r#"<p:spPr><a:xfrm><a:off x="1000" y="2000"/><a:ext cx="5000" cy="0"/></a:xfrm>"#,
        r#"<a:prstGeom prst="line"><a:avLst/></a:prstGeom>"#,
        r#"<a:ln w="19050"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></p:spPr></p:cxnSp></p:spTree>"#,
    );
    assert!(xml.contains(expected), "{xml}");
    assert!(!xml.contains("          "), "the synthesized markup carries no stray indentation: {xml}");
    assert_eq!(id, ObjectId::derive_shape(SLIDE_1, 4), "the id a follow-up edit would target");
    assert!(changes.covers_part_content_change(SLIDE_1));
    assert_eq!(part_xml(&edited, SLIDE_2), part_xml(&original, SLIDE_2), "nothing else moved");

    // One connector existed before, so the fresh one is `p:cxnSp#1`.
    assert!(explained(&original, &edited, SLIDE_1, EditOpKind::ConnectorInserted { at_cxn_index: 1 }));
    // The wrong index, and the `p:sp` contract, explain none of it.
    assert!(!explained(&original, &edited, SLIDE_1, EditOpKind::ConnectorInserted { at_cxn_index: 0 }));
    assert!(!explained(&original, &edited, SLIDE_1, EditOpKind::ShapeInserted { at_sp_index: 1 }));
}

/// The new line can be found again by the id it was reported under: the
/// very next edit can duplicate it.
#[test]
fn a_new_line_answers_to_the_id_it_was_given() {
    let original = two_slides(&slide("", ""), &slide("", ""));
    let (edited, id, _) =
        add_shape_and_reserialize_recording(&original, SLIDE_1, line_spec((400, 300)))
            .expect("a diagonal line");
    let (again, copy_id, _) = duplicate_shape_and_reserialize_recording(&edited, SLIDE_1, id)
        .expect("the reported id names the connector");
    assert_ne!(copy_id, id);
    assert_eq!(part_xml(&again, SLIDE_1).matches("<p:cxnSp>").count(), 2);
}

// ------------------------------------------------ copying across slides

/// The copy is the source's own markup under an id minted for the
/// destination, appended there; the source slide is byte-for-byte what it
/// was.
#[test]
fn a_shape_is_copied_onto_another_slide_whole() {
    let fill = r#"<a:solidFill><a:srgbClr val="112233"/></a:solidFill>"#;
    let original = two_slides(
        &slide("", &[sp(2, "Box", fill), cxn(3)].concat()),
        &slide("", &sp(7, "Already here", "")),
    );
    let (edited, new_id, changes) = copy_shape_to_part_and_reserialize_recording(
        &original,
        SLIDE_1,
        ObjectId::derive_shape(SLIDE_1, 2),
        SLIDE_2,
    )
    .expect("a plain shape can be carried");

    assert_eq!(part_xml(&edited, SLIDE_1), part_xml(&original, SLIDE_1), "the source is not touched");
    let dest = part_xml(&edited, SLIDE_2);
    let carried = sp(8, "Box", fill);
    assert!(dest.contains(&format!("{carried}</p:spTree>")), "{dest}");
    assert_eq!(new_id, ObjectId::derive_shape(SLIDE_2, 8), "minted past the destination's own ids");
    assert!(changes.covers_part_content_change(SLIDE_2));
    assert!(!changes.covers_part_content_change(SLIDE_1));

    assert!(explained(
        &original,
        &edited,
        SLIDE_2,
        EditOpKind::ShapeCopiedIn { connector: false, at_index: 1 }
    ));
    assert!(!explained(
        &original,
        &edited,
        SLIDE_2,
        EditOpKind::ShapeCopiedIn { connector: true, at_index: 1 }
    ));
    assert!(!explained(
        &original,
        &edited,
        SLIDE_2,
        EditOpKind::ShapeCopiedIn { connector: false, at_index: 0 }
    ));
}

/// A line travels the same way, flip and arrowhead included.
#[test]
fn a_line_is_copied_onto_another_slide_whole() {
    let original = two_slides(&slide("", &[sp(2, "Box", ""), cxn(3)].concat()), &slide("", ""));
    let (edited, new_id, _) = copy_shape_to_part_and_reserialize_recording(
        &original,
        SLIDE_1,
        ObjectId::derive_shape(SLIDE_1, 3),
        SLIDE_2,
    )
    .expect("a line can be carried");
    let dest = part_xml(&edited, SLIDE_2);
    assert!(dest.contains(&format!("{}</p:spTree>", cxn(2))), "{dest}");
    assert_eq!(new_id, ObjectId::derive_shape(SLIDE_2, 2));
    assert!(explained(
        &original,
        &edited,
        SLIDE_2,
        EditOpKind::ShapeCopiedIn { connector: true, at_index: 0 }
    ));
}

/// Naming the shape's own slide is the ordinary in-place duplicate.
#[test]
fn copying_to_the_same_slide_is_the_ordinary_duplicate() {
    let original = two_slides(&slide("", &sp(2, "Box", "")), &slide("", ""));
    let id = ObjectId::derive_shape(SLIDE_1, 2);
    let (copied, copied_id, _) =
        copy_shape_to_part_and_reserialize_recording(&original, SLIDE_1, id, SLIDE_1)
            .expect("same slide");
    let (duplicated, duplicated_id, _) =
        duplicate_shape_and_reserialize_recording(&original, SLIDE_1, id).expect("duplicate");
    assert_eq!(copied, duplicated);
    assert_eq!(copied_id, duplicated_id);
}

/// What leans on the source slide's relationships is refused with the
/// reason, and the document is not changed: a picture, a picture fill, a
/// link.
#[test]
fn what_leans_on_its_own_slide_is_refused_not_copied_broken() {
    let pic_fill = r#"<a:blipFill><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
    let linked = r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="Linked"><a:hlinkClick r:id="rId4"/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#;
    let original = two_slides(
        &slide("", &[sp(2, "Photo fill", pic_fill), pic(3), linked.to_string()].concat()),
        &slide("", ""),
    );
    for (cnvpr, expect) in [(2, "relationship"), (3, "picture"), (5, "relationship")] {
        let err = copy_shape_to_part_and_reserialize_recording(
            &original,
            SLIDE_1,
            ObjectId::derive_shape(SLIDE_1, cnvpr),
            SLIDE_2,
        )
        .expect_err("must be refused");
        match err {
            EditError::ShapeNotCopyable { reason, .. } => {
                assert!(reason.contains(expect), "shape {cnvpr}: {reason}");
            }
            other => panic!("shape {cnvpr}: expected ShapeNotCopyable, got {other}"),
        }
    }
}

/// A prefix declared only on the source slide's root would leave the copy
/// unparseable on a slide that does not declare it; with the same
/// declaration on both, or one the shape carries itself, it travels.
#[test]
fn a_prefix_the_destination_does_not_know_is_refused() {
    let ext = r#"<a:extLst><a:ext uri="{x}"><p14:marker val="1"/></a:ext></a:extLst>"#;
    let p14 = r#" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main""#;
    let id = ObjectId::derive_shape(SLIDE_1, 2);

    let undeclared = two_slides(&slide(p14, &sp(2, "Marked", ext)), &slide("", ""));
    let err = copy_shape_to_part_and_reserialize_recording(&undeclared, SLIDE_1, id, SLIDE_2)
        .expect_err("the destination cannot read p14:");
    assert!(matches!(err, EditError::ShapeNotCopyable { .. }), "{err}");

    let declared = two_slides(&slide(p14, &sp(2, "Marked", ext)), &slide(p14, ""));
    copy_shape_to_part_and_reserialize_recording(&declared, SLIDE_1, id, SLIDE_2)
        .expect("both slides bind p14: the same way");

    let inline = r#"<a:extLst><a:ext uri="{x}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{1}"/></a:ext></a:extLst>"#;
    let own = two_slides(&slide("", &sp(2, "Stamped", inline)), &slide("", ""));
    copy_shape_to_part_and_reserialize_recording(&own, SLIDE_1, id, SLIDE_2)
        .expect("a prefix the shape declares itself goes with it");
}

/// Unknown shape, unknown destination: the ordinary identity errors.
#[test]
fn copying_needs_a_real_shape_and_a_real_destination() {
    let original = two_slides(&slide("", &sp(2, "Box", "")), &slide("", ""));
    let id = ObjectId::derive_shape(SLIDE_1, 2);
    assert!(matches!(
        copy_shape_to_part_and_reserialize_recording(
            &original,
            SLIDE_1,
            ObjectId::derive_shape(SLIDE_1, 99),
            SLIDE_2
        ),
        Err(EditError::ShapeNotFound { .. })
    ));
    assert!(matches!(
        copy_shape_to_part_and_reserialize_recording(&original, SLIDE_1, id, "/ppt/slides/slide9.xml"),
        Err(EditError::PartNotFound { .. })
    ));
}
