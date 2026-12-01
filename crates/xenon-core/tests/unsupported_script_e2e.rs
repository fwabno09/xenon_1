//! SPEC-06's `unsupported-script` detector, wired end to end against a
//! real (non-corpus-file) `.xml` slide part: literal XML bytes ->
//! `xenon-xml`'s own standalone parser -> `xenon-model`'s lift ->
//! `xenon-layout` geometry resolution -> `xenon-verify`'s
//! `unsupported_script` detector -- the same real pipeline
//! `crates/xenon-core/tests/verify_off_slide_e2e.rs` proved for
//! `off-slide`, minus the OPC/zip container layer (this detector's own
//! input needs a slide part's lifted shape tree, not anything the
//! container adds, and `xenon_xml::rawtree::RawTree::parse` is the same
//! standalone entry point `xenon_model::package::Part::xml` calls
//! internally on a real container's own part bytes -- see that method's
//! own body). No new corpus `.pptx` fixture was built for this test:
//! `corpus/07_i18n` has real supported-script fixtures (Cyrillic) but none
//! in a script outside the v0.1 subset, and hand-assembling a full OPC
//! zip container inline here would test the container-open path this
//! detector does not touch, not the detector itself.
//!
//! `crates/xenon-core/src/verify.rs`'s own `run_geometry_detectors` (a
//! private function, unreachable from this external test binary) is where
//! production code performs this same shape-tree-to-`TextShape` join; that
//! module's own internal `#[cfg(test)]` module separately exercises the
//! real, private wiring directly (`collect_shape_facts_records_each_
//! shapes_own_real_text`, `run_geometry_detectors_flags_only_the_shape_
//! with_the_real_unsupported_script_run`) against an equivalent fixture.
//! This test instead proves the public [`detect_unsupported_script`]
//! contract itself against a genuinely parsed-and-lifted tree, from
//! outside the crate, the same public-API vantage point
//! `verify_off_slide_e2e.rs` uses for `off-slide`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_layout::geometry::resolve_shape_rects;
use xenon_model::lift::lift_part;
use xenon_model::tree::ShapeNode;
use xenon_verify::json::JsonValue;
use xenon_verify::unsupported_script::{detect_unsupported_script, TextShape};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

const PART_NAME: &str = "/ppt/slides/slide1.xml";

/// Two real `p:sp` shapes, same schema `corpus/00_smoke/ascii-text.pptx`'s
/// own authored `slide1.xml` uses (`tools/fixture-src/00_smoke/ascii-text/
/// ppt/slides/slide1.xml`): shape 2 ("Latin box") carries a plain Latin
/// run; shape 3 ("Mongolian box") carries a run mixing an unsupported
/// Mongolian-script word between two Latin words -- the task's own "mixed
/// supported/unsupported runs in one fixture" real-test shape, now against
/// a genuinely lifted tree rather than a hand-built `TextShape`.
const SLIDE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Latin box"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="914400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Hello world</a:t>
            </a:r>
            <a:endParaRPr lang="en-US"/>
          </a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="Mongolian box"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="3200400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Hello ᠮᠣᠩᠭᠣᠯ world</a:t>
            </a:r>
            <a:endParaRPr lang="en-US"/>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

/// Real open (`RawTree::parse`) + real lift (`lift_part`) + real geometry
/// resolution (`resolve_shape_rects`) + the exact `ShapeFacts::text`-style
/// join `verify.rs`'s own `shape_text`/`collect_shape_facts` perform,
/// reproduced here against the literal fixture above.
fn real_text_shapes() -> Vec<TextShape> {
    let xml_limits = XmlLimits::default();
    let tree =
        RawTree::parse(SLIDE_XML.as_bytes(), &xml_limits).expect("fixture XML is well-formed");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, PART_NAME, &mut diags)
        .expect("lift is infallible for this fixture")
        .expect("fixture has a cSld/spTree spine");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");

    let rects = resolve_shape_rects(&lifted.tree);
    assert_eq!(rects.len(), 2, "both xfrm-bearing shapes must resolve");

    let [ShapeNode::Shape(latin_shape), ShapeNode::Shape(mongolian_shape)] =
        lifted.tree.shapes.as_slice()
    else {
        panic!(
            "fixture must lift to exactly two top-level p:sp shapes, got {:?}",
            lifted.tree.shapes
        );
    };
    let text_of = |shape: &xenon_model::tree::Shape| -> String {
        shape.body.as_ref().map_or_else(String::new, |body| {
            body.paragraphs
                .iter()
                .flat_map(|p| p.runs.iter())
                .map(|r| r.text.as_str())
                .collect()
        })
    };
    assert_eq!(text_of(latin_shape), "Hello world");
    assert!(
        text_of(mongolian_shape).contains("Hello") && text_of(mongolian_shape).contains("world"),
        "sanity: the Mongolian shape's own run text must still carry its Latin neighbors"
    );

    rects
        .iter()
        .map(|rect| {
            let text = if rect.id == latin_shape.id {
                text_of(latin_shape)
            } else {
                text_of(mongolian_shape)
            };
            TextShape { rect: *rect, text }
        })
        .collect()
}

#[test]
fn real_lifted_fixture_flags_only_the_shape_with_the_unsupported_run() {
    let shapes = real_text_shapes();
    let latin_id = match &shapes.iter().find(|s| s.text == "Hello world") {
        Some(s) => s.rect.id,
        None => panic!("Latin shape not found in {shapes:?}"),
    };
    let mongolian_id = shapes
        .iter()
        .find(|s| s.text != "Hello world")
        .expect("Mongolian shape present")
        .rect
        .id;
    assert_ne!(
        latin_id, mongolian_id,
        "sanity: two distinct real shape ids"
    );

    let out = detect_unsupported_script(&shapes, 1);
    assert_eq!(
        out.len(),
        1,
        "exactly one finding: the Latin-only shape must never flag, got {out:?}"
    );
    let d = &out[0];
    assert_eq!(
        d.object_id, mongolian_id,
        "the one finding must target the real Mongolian-carrying shape's own ObjectId, not the \
         Latin one"
    );
    assert_eq!(d.slide, 1);
    let detail = d.detail.as_ref().expect("detail present");
    assert_eq!(
        detail,
        &vec![("script".to_string(), JsonValue::str("Mongolian"))],
        "detail must name the real unsupported script found in this shape's real lifted text"
    );

    // Geometry must be the real resolved rect (DX-INV-2), matching the
    // fixture's own authored a:off/a:ext for shape id=3.
    let geometry = d.geometry.expect("geometry present");
    assert_eq!(geometry.x, 914_400);
    assert_eq!(geometry.y, 3_200_400);
    assert_eq!(geometry.cx, 6_096_000);
    assert_eq!(geometry.cy, 1_143_000);
}

#[test]
fn real_lifted_fixture_pure_latin_shape_alone_never_false_positives() {
    let shapes = real_text_shapes();
    let latin_only: Vec<TextShape> = shapes
        .into_iter()
        .filter(|s| s.text == "Hello world")
        .collect();
    assert_eq!(latin_only.len(), 1, "sanity: one Latin-only shape");
    let out = detect_unsupported_script(&latin_only, 1);
    assert!(
        out.is_empty(),
        "a real, well-formed, pure-Latin fixture shape must not false-positive: {out:?}"
    );
}
