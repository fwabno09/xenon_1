//! The three write primitives behind `set_shape_hidden`,
//! `set_shape_fill_alpha`/`set_shape_line_alpha` and
//! `set_slide_transition`/`set_slide_advance`: the exact markup each one
//! writes (checked against what PowerPoint itself wrote for the same
//! request), what each refuses, and that the loss detector explains
//! exactly these changes and nothing beside them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    read_slide_transition, set_shape_alpha_and_reserialize_recording,
    set_shape_fill_and_reserialize, set_shape_identity_and_reserialize_recording,
    set_slide_transition_and_reserialize_recording, AlphaTarget, EditError, IdentityWrite,
    ShapeFillEdit, TransitionEffect, TransitionSide, TransitionSpeed, TransitionWrite,
};
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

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

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

fn pkg(slide_xml: &str) -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
    ])
}

fn slide_xml(package: &[u8]) -> String {
    let limits = OpcLimits::default();
    let inv = read_inventory(package, &limits).expect("package parses");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part");
    String::from_utf8(
        read_member_bytes(package, entry, &limits)
            .expect("reads")
            .bytes,
    )
    .expect("utf-8")
}

fn shape(cnvpr_id: u32) -> ObjectId {
    ObjectId::derive_shape(SLIDE_PART, cnvpr_id)
}

fn explained(before: &[u8], after: &[u8], target: EditTarget, op: EditOpKind) -> bool {
    detect_losses(before, after, SLIDE_PART, Some(target), &[op])
        .expect("detect_losses runs")
        .is_clean()
}

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn shapes_slide(shapes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

fn sp(id: u32, name: &str, sp_pr: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}" descr="alt"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{sp_pr}</p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>X</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn alpha_fixture() -> Vec<u8> {
    pkg(&shapes_slide(&[
        sp(2, "Plain", r#"<a:solidFill><a:srgbClr val="112233"/></a:solidFill>"#),
        sp(
            3,
            "Themed",
            r#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alphaMod val="50000"/></a:schemeClr></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="445566"><a:alpha val="20000"/></a:srgbClr></a:solidFill></a:ln>"#,
        ),
        sp(4, "StyleOnly", ""),
        sp(
            5,
            "Gradient",
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst></a:gradFill>"#,
        ),
    ]
    .concat()))
}

// ------------------------------------------------------------ transparency

/// Where PowerPoint puts it: `a:alpha` as the colour's LAST child. And
/// back to opaque is back to the very bytes the slide started with.
#[test]
fn fill_transparency_lands_last_in_the_colour_and_opaque_takes_it_away() {
    let original = alpha_fixture();
    let (edited, changes) = set_shape_alpha_and_reserialize_recording(
        &original,
        SLIDE_PART,
        shape(2),
        AlphaTarget::Fill,
        70_000,
    )
    .expect("a solid fill takes a transparency");
    let xml = slide_xml(&edited);
    assert!(
        xml.contains(r#"<a:solidFill><a:srgbClr val="112233"><a:alpha val="70000"/></a:srgbClr></a:solidFill>"#),
        "{xml}"
    );
    assert!(
        changes.covers_part_content_change(SLIDE_PART),
        "the edit must declare what it touched"
    );
    assert!(explained(
        &original,
        &edited,
        EditTarget::Shape { shape_id: shape(2) },
        EditOpKind::ShapeFillAlphaSet
    ));

    let (opaque, _) = set_shape_alpha_and_reserialize_recording(
        &edited,
        SLIDE_PART,
        shape(2),
        AlphaTarget::Fill,
        100_000,
    )
    .expect("opaque is a value too");
    assert_eq!(
        slide_xml(&opaque),
        slide_xml(&original),
        "fully opaque writes no a:alpha, and the colour goes back to its self-closing form"
    );
}

/// The value REPLACES the colour's coverage -- an `a:alphaMod` is
/// removed, an existing `a:alpha` overwritten -- and every other
/// modifier survives in place.
#[test]
fn transparency_replaces_older_coverage_and_keeps_luminance() {
    let original = alpha_fixture();
    let (fill, _) = set_shape_alpha_and_reserialize_recording(
        &original,
        SLIDE_PART,
        shape(3),
        AlphaTarget::Fill,
        60_000,
    )
    .expect("a theme colour takes a transparency");
    let xml = slide_xml(&fill);
    assert!(
        xml.contains(r#"<a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="60000"/></a:schemeClr>"#),
        "{xml}"
    );
    assert!(explained(
        &original,
        &fill,
        EditTarget::Shape { shape_id: shape(3) },
        EditOpKind::ShapeFillAlphaSet
    ));

    let (line, _) = set_shape_alpha_and_reserialize_recording(
        &original,
        SLIDE_PART,
        shape(3),
        AlphaTarget::Line,
        50_000,
    )
    .expect("an outline colour takes one too");
    let xml = slide_xml(&line);
    assert!(
        xml.contains(r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="445566"><a:alpha val="50000"/></a:srgbClr></a:solidFill></a:ln>"#),
        "{xml}"
    );
    assert!(explained(
        &original,
        &line,
        EditTarget::Shape { shape_id: shape(3) },
        EditOpKind::ShapeLineAlphaSet
    ));
    // And the outline op is not the fill op: claiming one for the other
    // leaves the change unexplained.
    assert!(!explained(
        &original,
        &line,
        EditTarget::Shape { shape_id: shape(3) },
        EditOpKind::ShapeFillAlphaSet
    ));
}

/// Nothing to make transparent: a shape with no fill of its own, and a
/// gradient. Refused, not given an invented colour.
#[test]
fn transparency_refuses_a_shape_with_no_solid_colour_of_its_own() {
    let original = alpha_fixture();
    for (id, which) in [
        (4, AlphaTarget::Fill),
        (5, AlphaTarget::Fill),
        (2, AlphaTarget::Line),
    ] {
        let err = set_shape_alpha_and_reserialize_recording(
            &original,
            SLIDE_PART,
            shape(id),
            which,
            50_000,
        )
        .expect_err("nothing to make transparent");
        assert!(
            matches!(err, EditError::ShapeHasNoSolidColor { line, .. } if line == (which == AlphaTarget::Line)),
            "shape {id}: {err:?}"
        );
    }
    let err = set_shape_alpha_and_reserialize_recording(
        &original,
        SLIDE_PART,
        shape(2),
        AlphaTarget::Fill,
        100_001,
    )
    .expect_err("past opaque");
    assert!(
        matches!(
            err,
            EditError::InvalidAlpha {
                alpha_pct1000: 100_001,
                ..
            }
        ),
        "{err:?}"
    );
}

/// The contract covers coverage and nothing else: a colour CHANGE
/// claimed as a transparency edit is reported.
#[test]
fn a_colour_change_is_not_a_transparency_edit() {
    let original = alpha_fixture();
    let recoloured = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape(2),
        ShapeFillEdit::Solid {
            rgb_hex: "ABCDEF".to_string(),
        },
    )
    .expect("recolour");
    assert!(!explained(
        &original,
        &recoloured,
        EditTarget::Shape { shape_id: shape(2) },
        EditOpKind::ShapeFillAlphaSet
    ));
}

// ------------------------------------------------------------------ hidden

/// `hidden="1"` to hide, the attribute REMOVED to show -- PowerPoint's
/// own two forms -- and nothing else on `p:cNvPr` moves.
#[test]
fn hiding_writes_hidden_1_and_showing_removes_the_attribute() {
    let original = alpha_fixture();
    let hide = IdentityWrite {
        hidden: Some(true),
        ..IdentityWrite::default()
    };
    let (hidden, _) =
        set_shape_identity_and_reserialize_recording(&original, SLIDE_PART, shape(2), hide)
            .expect("hide");
    let xml = slide_xml(&hidden);
    assert!(
        xml.contains(r#"<p:cNvPr id="2" name="Plain" descr="alt" hidden="1"/>"#),
        "{xml}"
    );
    let target = EditTarget::Shape { shape_id: shape(2) };
    assert!(explained(
        &original,
        &hidden,
        target,
        EditOpKind::ShapeHiddenSet
    ));
    // The name/alt-text contract does not cover it, and vice versa.
    assert!(!explained(
        &original,
        &hidden,
        target,
        EditOpKind::ShapeIdentitySet
    ));

    let show = IdentityWrite {
        hidden: Some(false),
        ..IdentityWrite::default()
    };
    let (shown, _) =
        set_shape_identity_and_reserialize_recording(&hidden, SLIDE_PART, shape(2), show)
            .expect("show");
    assert_eq!(slide_xml(&shown), slide_xml(&original));

    // A hide that also renames is two changes, and the hide contract
    // explains only one of them.
    let both = IdentityWrite {
        hidden: Some(true),
        name: Some("Renamed".to_string()),
        ..IdentityWrite::default()
    };
    let (both, _) =
        set_shape_identity_and_reserialize_recording(&original, SLIDE_PART, shape(2), both)
            .expect("both");
    assert!(!explained(
        &original,
        &both,
        target,
        EditOpKind::ShapeHiddenSet
    ));
}

// -------------------------------------------------------------- transitions

fn slide_with_tail(tail: &str) -> Vec<u8> {
    pkg(&format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{tail}</p:sld>"#
    ))
}

fn transition_markup(package: &[u8]) -> Option<String> {
    let xml = slide_xml(package);
    let start = xml.find("<p:transition")?;
    let rest = &xml[start..];
    let end = rest
        .find("</p:transition>")
        .map(|e| e + "</p:transition>".len())
        .or_else(|| rest.find("/>").map(|e| e + 2))?;
    Some(rest[..end].to_string())
}

fn effect(effect: TransitionEffect) -> TransitionWrite {
    TransitionWrite {
        effect: Some(effect),
        ..TransitionWrite::default()
    }
}

/// ECMA's `CT_Slide` order is cSld, clrMapOvr, transition, timing,
/// extLst: a new transition goes BEFORE an existing `p:timing`.
#[test]
fn a_new_transition_goes_where_ecma_puts_it() {
    let original = slide_with_tail(r#"<p:timing><p:tnLst/></p:timing>"#);
    let (edited, changes) = set_slide_transition_and_reserialize_recording(
        &original,
        SLIDE_PART,
        effect(TransitionEffect::Push {
            toward: TransitionSide::Up,
        }),
    )
    .expect("insert");
    let xml = slide_xml(&edited);
    assert!(
        xml.contains(r#"</p:clrMapOvr><p:transition><p:push dir="u"/></p:transition><p:timing>"#),
        "{xml}"
    );
    assert!(changes.covers_part_content_change(SLIDE_PART));
    assert!(explained(
        &original,
        &edited,
        EditTarget::Part,
        EditOpKind::SlideTransitionSet
    ));
}

/// PowerPoint's own markup for each option, attribute order included.
#[test]
fn each_effect_writes_what_powerpoint_writes() {
    let original = slide_with_tail("");
    let cases = [
        (
            TransitionEffect::Fade {
                through_black: false,
            },
            "<p:fade/>",
        ),
        (
            TransitionEffect::Fade {
                through_black: true,
            },
            r#"<p:fade thruBlk="1"/>"#,
        ),
        (
            TransitionEffect::Cut {
                through_black: true,
            },
            r#"<p:cut thruBlk="1"/>"#,
        ),
        (
            TransitionEffect::Push {
                toward: TransitionSide::Left,
            },
            "<p:push/>",
        ),
        (
            TransitionEffect::Wipe {
                toward: TransitionSide::Down,
            },
            r#"<p:wipe dir="d"/>"#,
        ),
        (
            TransitionEffect::Split {
                vertical: false,
                inward: false,
            },
            "<p:split/>",
        ),
        (
            TransitionEffect::Split {
                vertical: true,
                inward: true,
            },
            r#"<p:split orient="vert" dir="in"/>"#,
        ),
    ];
    for (e, markup) in cases {
        let (edited, _) =
            set_slide_transition_and_reserialize_recording(&original, SLIDE_PART, effect(e))
                .expect("write");
        assert_eq!(
            transition_markup(&edited).as_deref(),
            Some(format!("<p:transition>{markup}</p:transition>").as_str()),
            "{e:?}"
        );
    }
}

/// The effect op and the advance op each leave the other's half alone,
/// and speed sits first among the attributes, as ECMA and PowerPoint
/// order them.
#[test]
fn the_effect_and_the_advance_do_not_clobber_each_other() {
    let original = slide_with_tail("");
    let (a, _) = set_slide_transition_and_reserialize_recording(
        &original,
        SLIDE_PART,
        TransitionWrite {
            advance_on_click: Some(false),
            advance_after_ms: Some(Some(3000)),
            ..TransitionWrite::default()
        },
    )
    .expect("advance alone");
    assert_eq!(
        transition_markup(&a).as_deref(),
        Some(r#"<p:transition advClick="0" advTm="3000"/>"#)
    );
    let (b, _) = set_slide_transition_and_reserialize_recording(
        &a,
        SLIDE_PART,
        TransitionWrite {
            effect: Some(TransitionEffect::Wipe {
                toward: TransitionSide::Right,
            }),
            speed: Some(TransitionSpeed::Medium),
            ..TransitionWrite::default()
        },
    )
    .expect("effect keeps the advance");
    assert_eq!(
        transition_markup(&b).as_deref(),
        Some(
            r#"<p:transition spd="med" advClick="0" advTm="3000"><p:wipe dir="r"/></p:transition>"#
        )
    );
}

/// No effect and default advancing is no transition at all -- the
/// element goes, as it does when PowerPoint's own transition is set to
/// None -- and the slide is byte-identical to the one that never had it.
#[test]
fn no_effect_and_default_advancing_removes_the_element() {
    let original = slide_with_tail("");
    let (faded, _) = set_slide_transition_and_reserialize_recording(
        &original,
        SLIDE_PART,
        effect(TransitionEffect::Fade {
            through_black: false,
        }),
    )
    .expect("fade");
    let (none, _) = set_slide_transition_and_reserialize_recording(
        &faded,
        SLIDE_PART,
        effect(TransitionEffect::None),
    )
    .expect("none");
    assert_eq!(slide_xml(&none), slide_xml(&original));
    assert!(explained(
        &faded,
        &none,
        EditTarget::Part,
        EditOpKind::SlideTransitionSet
    ));
}

/// PowerPoint's wrapped form, verbatim from what it saved for a slow
/// fade with a sound. Read from its Fallback; replaced WHOLE by the plain
/// element, so no stale copy survives in the Choice; the sound rides
/// along, and the custom duration does not, because a speed was set.
#[test]
fn powerpoints_wrapped_form_is_read_from_its_fallback_and_replaced_whole() {
    let wrapped = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14"><p:transition spd="slow" p14:dur="2000" advTm="4000"><p14:vortex dir="r"/><p:sndAc><p:stSnd><p:snd r:embed="rId9" name="chime.wav" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></p:stSnd></p:sndAc></p:transition></mc:Choice><mc:Fallback><p:transition spd="slow" advTm="4000"><p:fade/><p:sndAc><p:stSnd><p:snd r:embed="rId9" name="chime.wav" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></p:stSnd></p:sndAc></p:transition></mc:Fallback></mc:AlternateContent>"#;
    let original = slide_with_tail(wrapped);

    let limits = XmlLimits::default();
    let xml = slide_xml(&original);
    let tree = RawTree::parse(xml.as_bytes(), &limits).expect("parses");
    let view = read_slide_transition(&tree).expect("the wrapped form is a transition");
    assert_eq!(
        view.effect, "fade",
        "the Fallback's effect, not the Choice's vortex"
    );
    assert_eq!(view.speed, TransitionSpeed::Slow);
    assert_eq!(view.advance_after_ms, Some(4000));

    let (edited, _) = set_slide_transition_and_reserialize_recording(
        &original,
        SLIDE_PART,
        TransitionWrite {
            speed: Some(TransitionSpeed::Medium),
            ..TransitionWrite::default()
        },
    )
    .expect("speed");
    let xml = slide_xml(&edited);
    assert!(!xml.contains("AlternateContent"), "{xml}");
    assert!(!xml.contains("vortex"), "{xml}");
    assert_eq!(
        transition_markup(&edited).as_deref(),
        Some(
            r#"<p:transition spd="med" advTm="4000"><p:fade/><p:sndAc><p:stSnd><p:snd r:embed="rId9" name="chime.wav" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></p:stSnd></p:sndAc></p:transition>"#
        )
    );
    assert!(explained(
        &original,
        &edited,
        EditTarget::Part,
        EditOpKind::SlideTransitionSet
    ));
}

/// The reader's vocabulary is the writer's: what is written reads back
/// as the same words.
#[test]
fn the_reader_speaks_the_writers_vocabulary() {
    let original = slide_with_tail("");
    let (edited, _) = set_slide_transition_and_reserialize_recording(
        &original,
        SLIDE_PART,
        TransitionWrite {
            effect: Some(TransitionEffect::Split {
                vertical: true,
                inward: false,
            }),
            speed: Some(TransitionSpeed::Slow),
            advance_on_click: Some(false),
            advance_after_ms: Some(Some(2500)),
        },
    )
    .expect("write");
    let xml = slide_xml(&edited);
    let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
    let view = read_slide_transition(&tree).expect("has one");
    assert_eq!(view.effect, "split");
    assert_eq!(view.direction, Some("vertical_out"));
    assert!(!view.through_black);
    assert_eq!(view.speed, TransitionSpeed::Slow);
    assert!(!view.advance_on_click);
    assert_eq!(view.advance_after_ms, Some(2500));

    let bare = slide_xml(&original);
    let tree = RawTree::parse(bare.as_bytes(), &XmlLimits::default()).expect("parses");
    assert_eq!(read_slide_transition(&tree), None);
}
