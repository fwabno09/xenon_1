//! Appendix E's `transition` object through the real public entry point,
//! `Engine::open` + `Engine::compile_timeline`, for the three ways a slide
//! comes to have one:
//!
//! - **PowerPoint's own form.** PowerPoint stores every transition with a
//!   custom duration inside `mc:AlternateContent` (`p14:dur` in the
//!   `mc:Choice`, the plain ECMA element in the `mc:Fallback`) and writes
//!   no plain `p:transition` at all, so a reader that only looked for the
//!   plain element reported no transition for real PowerPoint decks. The
//!   markup below is that form, namespace declarations included.
//! - **An effect outside Appendix E's six kinds**, which crosses as a
//!   marked `cut` with its reason and keeps its diagnostic.
//! - **This engine's own `set_slide_transition`/`set_slide_advance` ops**,
//!   so what the editor writes is what the timeline reads.
//!
//! The deck is synthetic (built here, no corpus file), so every byte under
//! test is visible in this file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};

/// Same minimal stored-zip builder as `custgeom_polygon_e2e.rs`'s own --
/// standalone integration-test files each carry their own copy (no shared
/// test helper module exists in this suite).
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

/// A slide with one plain shape and `root_level_extra` after `p:cSld`
/// (`p:transition`'s and `p:timing`'s own place in `CT_Slide`).
fn slide(root_level_extra: &str) -> Vec<u8> {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
            r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#,
            r#"<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>"#,
            r#"<p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Box"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
            r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>"#,
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:spTree></p:cSld>"#,
            r#"<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{}</p:sld>"#
        ),
        root_level_extra
    )
    .into_bytes()
}

/// PowerPoint's form for a base effect with a custom duration: the same
/// push in both branches, `p14:dur` only in the Choice.
const WRAPPED_PUSH: &str = concat!(
    r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
    r#"<mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14">"#,
    r#"<p:transition spd="slow" p14:dur="2000" advTm="4000"><p:push dir="u"/></p:transition></mc:Choice>"#,
    r#"<mc:Fallback><p:transition spd="slow" advTm="4000"><p:push dir="u"/></p:transition></mc:Fallback>"#,
    r#"</mc:AlternateContent>"#
);

/// PowerPoint's form for an effect newer than ECMA-376: `p14:vortex` in the
/// Choice, the `p:fade` PowerPoint chose as its stand-in in the Fallback.
const WRAPPED_VORTEX: &str = concat!(
    r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
    r#"<mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14">"#,
    r#"<p:transition spd="slow" p14:dur="3000"><p14:vortex dir="r"/></p:transition></mc:Choice>"#,
    r#"<mc:Fallback><p:transition spd="slow"><p:fade/></p:transition></mc:Fallback>"#,
    r#"</mc:AlternateContent>"#
);

/// A real ECMA-376 effect outside Appendix E's six, plus a timing tree
/// whose one behavior targets a shape that does not exist -- so the slide
/// has a transition diagnostic AND a timing diagnostic, in that order.
const ZOOM_AND_BROKEN_TIMING: &str = concat!(
    r#"<p:transition spd="med"><p:zoom/></p:transition>"#,
    r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" nodeType="tmRoot"><p:childTnLst>"#,
    r#"<p:set><p:cBhvr><p:cTn id="2" dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="99"/></p:tgtEl>"#,
    r#"<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr>"#,
    r#"<p:to><p:strVal val="visible"/></p:to></p:set>"#,
    r#"</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
);

fn transition_deck() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide3.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;
    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
    <p:sldId id="258" r:id="rId3"/>
  </p:sldIdLst>
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#;
    const PRESENTATION_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide3.xml"/>
</Relationships>"#;

    let slide1 = slide(WRAPPED_PUSH);
    let slide2 = slide(WRAPPED_VORTEX);
    let slide3 = slide(ZOOM_AND_BROKEN_TIMING);
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
        ("ppt/slides/slide1.xml", &slide1),
        ("ppt/slides/slide2.xml", &slide2),
        ("ppt/slides/slide3.xml", &slide3),
    ])
}

fn open(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("deck opens")
}

fn open_corpus(name: &str) -> Engine {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    let bytes =
        fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()));
    open(&bytes)
}

/// The IR document of a slide with a transition and no `p:timing`.
fn ir_with_transition(slide: u32, transition: &str) -> String {
    format!(
        r#"{{"ir_version":"0.1","slide":{slide},"transition":{transition},"span_end_ms":null,"nodes":[],"diagnostics":[],"requires_media_runtime":false,"media_deps":[]}}"#
    )
}

/// The common real-deck case: the Choice is the Fallback plus a duration,
/// so it is the one read and the authored 2000 ms reaches the IR.
#[test]
fn powerpoints_wrapped_base_effect_crosses_with_its_custom_duration() {
    let mut engine = open(&transition_deck());
    assert_eq!(
        engine.compile_timeline(0).expect("slide 0 compiles"),
        ir_with_transition(
            0,
            r#"{"kind":"push","dir":"u","duration_ms":2000,"advance":{"on_click":true,"after_ms":4000}}"#
        )
    );
}

/// A newer effect reads as PowerPoint's own stand-in from the Fallback: a
/// typed fade, no duration (the Choice's 3000 ms belongs to the vortex),
/// and no diagnostic from the branch that was not read.
#[test]
fn powerpoints_wrapped_newer_effect_crosses_as_its_fallback() {
    let mut engine = open(&transition_deck());
    assert_eq!(
        engine.compile_timeline(1).expect("slide 1 compiles"),
        ir_with_transition(
            1,
            r#"{"kind":"fade","duration_ms":null,"advance":{"on_click":true}}"#
        )
    );
}

/// `p:zoom` is outside the six kinds: a marked `cut` with its reason, and
/// its diagnostic comes before the timing tree's, the order the two
/// elements stand in the slide. The timing tree still compiles beside it.
#[test]
fn an_effect_outside_the_six_kinds_crosses_as_a_marked_cut_beside_the_timing() {
    let mut engine = open(&transition_deck());
    let json = engine.compile_timeline(2).expect("slide 2 compiles");
    assert!(
        json.starts_with(concat!(
            r#"{"ir_version":"0.1","slide":2,"transition":{"kind":"cut","approx":"opaque_as_cut","#,
            r#""reason":"unsupported-transition: p:zoom","duration_ms":null,"advance":{"on_click":true}},"#
        )),
        "{json}"
    );
    assert!(json.contains(r#""id":"n2","kind":"effect""#), "{json}");
    let transition_diag = json
        .find(r#"{"class":"unsupported-feature","detail":"unsupported-transition: p:zoom"}"#)
        .unwrap_or_else(|| panic!("the transition diagnostic: {json}"));
    let timing_diag = json
        .find(r#"{"class":"broken-reference","detail":"p:spTgt@spid=99"#)
        .unwrap_or_else(|| panic!("the timing diagnostic: {json}"));
    assert!(transition_diag < timing_diag, "{json}");
}

/// What the engine's own ops write, the timeline reads -- in the ops' own
/// vocabulary on the way in and Appendix E's on the way out -- and a
/// cleared transition leaves no `transition` key at all (AC-REQ-6:
/// present or absent per slide).
#[test]
fn a_transition_written_by_the_ops_crosses_and_a_cleared_one_disappears() {
    let mut engine = open_corpus("three-slides.pptx");
    assert!(
        !engine
            .compile_timeline(1)
            .expect("compiles")
            .contains("transition"),
        "the fixture authors no transition"
    );

    engine
        .apply_transaction(
            r#"{"ops":[
                {"set_slide_transition":{"slide":1,"effect":"split","direction":"vertical_in","speed":"medium"}},
                {"set_slide_advance":{"slide":1,"on_click":false,"after_ms":2500}}
            ]}"#,
        )
        .expect("both apply");
    let json = engine.compile_timeline(1).expect("compiles");
    assert!(
        json.contains(
            r#""transition":{"kind":"split","dir":"vert-in","duration_ms":null,"advance":{"on_click":false,"after_ms":2500}}"#
        ),
        "{json}"
    );
    assert!(
        !engine
            .compile_timeline(0)
            .expect("compiles")
            .contains("transition"),
        "the other slides are untouched"
    );

    engine
        .apply_transaction(
            r#"{"ops":[
                {"set_slide_transition":{"slide":1,"effect":"none"}},
                {"set_slide_advance":{"slide":1,"on_click":true,"after_ms":null}}
            ]}"#,
        )
        .expect("clear applies");
    let json = engine.compile_timeline(1).expect("compiles");
    assert!(!json.contains("transition"), "{json}");
}

/// An op over PowerPoint's wrapped form replaces the whole wrapper with
/// the plain element built from the Fallback (`xenon_model::edit`'s
/// documented behavior), so the timeline then reads the op's result: the
/// same push, the new advance, and no duration -- the op does not carry
/// `p14:dur`.
#[test]
fn an_op_over_the_wrapped_form_is_read_back_as_the_plain_element_it_wrote() {
    let mut engine = open(&transition_deck());
    engine
        .apply_transaction(r#"{"ops":[{"set_slide_advance":{"slide":0,"on_click":false}}]}"#)
        .expect("applies");
    assert_eq!(
        engine.compile_timeline(0).expect("compiles"),
        ir_with_transition(
            0,
            r#"{"kind":"push","dir":"u","duration_ms":null,"advance":{"on_click":false,"after_ms":4000}}"#
        )
    );
}
