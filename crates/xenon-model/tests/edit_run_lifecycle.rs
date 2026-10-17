//! Unit + synthetic round-trip tests for this session's run-list-structural
//! primitives, `xenon_model::edit::{insert_run_and_reserialize,
//! delete_run_and_reserialize}` -- the sibling-insertion/removal
//! counterpart of `set_run_text_and_reserialize`, which only ever REPLACES
//! an EXISTING run's own text and can neither grow nor shrink a
//! paragraph's own run count (see that module's own doc comment for the
//! full scope statement).
//!
//! Deliberately a **standalone file** (not an addition to
//! `crates/xenon-model/tests/edit.rs`), matching the precedent
//! `tests/edit_xfrm_attr_overwrite.rs` already set: this repo is under
//! heavy concurrent multi-agent development as of this slice, and
//! `tests/edit.rs`/`src/{edit.rs,emit.rs}` all carry unrelated,
//! independently in-flight changes -- landing here needs no shared
//! `tests/common` module and cannot collide with any of that.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    delete_run_and_reserialize, insert_run_and_reserialize, set_run_text_and_reserialize, EditError,
};
use xenon_model::lift::lift_part;
use xenon_model::loss::detect_losses;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{Shape, ShapeNode};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ------------------------------------------------------- synthetic fixture

/// The smallest-package-that-opens hand-built ZIP pattern this crate's own
/// `tests/package_read.rs`/`tests/edit.rs`/`tests/edit_xfrm_attr_overwrite.rs`
/// all already establish (Stored, method 0 -- compression method is
/// irrelevant to what's under test here).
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

/// Eight shapes, each isolating one concern this task's own primitives
/// need proved:
///
/// - `id="2"` `MultiRun`: three plain runs ("One"/"Two"/"Three"), no
///   `a:pPr`, no `a:endParaRPr` -- the baseline splice-position fixture
///   (start/middle/end, no trailing bag content to worry about).
/// - `id="3"` `SoloWithEndParaRPr`: ONE run plus a trailing
///   `<a:endParaRPr/>` -- confirmed against real `corpus/00_smoke` fixtures
///   before writing this (`ascii-text.pptx`/`one-title.pptx` both author
///   exactly this shape: one run, then `a:endParaRPr`) -- the critical
///   regression fixture for the append-at-`runs.len()` trailing-bag-content
///   placement fix (`xenon_model::emit::emit_paragraph_with_appended_run`).
/// - `id="4"` `EmptyParagraph`: ZERO runs, no `a:pPr`, only
///   `<a:endParaRPr/>` -- exercises inserting the very FIRST run into an
///   otherwise-bare paragraph, where the pre-insert "trailing edge" is
///   `Anchor::AtStart` (no typed sibling precedes `a:endParaRPr` at all)
///   rather than `Anchor::AfterTyped`.
/// - `id="5"` `WithPPr`: `a:pPr algn="ctr"`, one run, trailing
///   `a:endParaRPr` -- proves `a:pPr` survives both an append-at-end
///   insert and a delete-to-zero, and that the trailing-edge ordinal is
///   correctly derived from the LAST run (not `a:pPr`) when both exist.
/// - `id="6"` `DeleteDown`: exactly one run, no `a:endParaRPr` -- the
///   plain "delete the only run, no trailing content to preserve" case.
/// - `id="7"` `Sibling`: an unrelated shape, untouched by every edit this
///   file makes to any other shape.
/// - `id="8"` `Group1` (`p:grpSp`) containing `id="9"` `Nested` one level
///   deep -- the group-aware-reach fixture, mirroring
///   `tests/edit.rs`'s own `SLIDE_GROUP_XML` shape.
const SLIDE_RUNLIST_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="MultiRun"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>One</a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>Two</a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>Three</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="SoloWithEndParaRPr"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>Solo</a:t></a:r><a:endParaRPr lang="en-US" dirty="0"/></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="EmptyParagraph"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="WithPPr"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US"/><a:t>Centered</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="DeleteDown"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>OnlyOne</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="Sibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>SiblingText</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="8" name="Group1"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="9" name="Nested"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>NestedText</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_runlist_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_RUNLIST_XML),
    ])
}

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

/// Every part other than `edited_part` must be byte-identical (compressed
/// bytes, method, and CRC32 all untouched) between `before` and `after` --
/// same check `tests/edit.rs`'s own `assert_only_named_part_changed`
/// performs, duplicated here rather than shared (this file's own doc
/// comment: no `tests/common` module).
fn assert_only_named_part_changed(before: &[u8], after: &[u8], edited_part: &str) {
    let summary = detect_losses(before, after, edited_part, None, &[])
        .expect("detect_losses must not error on these well-formed fixtures");
    let foreign: Vec<_> = summary
        .unexplained
        .iter()
        .filter(|row| row.part != edited_part)
        .collect();
    assert!(
        foreign.is_empty(),
        "every part other than {edited_part:?} must be byte-identical; found: {foreign:?}"
    );
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, the same oracle every `resolve_*`
/// helper in `tests/edit.rs` already uses) and return the target shape,
/// searching top-level shapes first and then one level into any
/// `p:grpSp` (covers both the top-level and the `id="9"`-nested fixture
/// shapes with one helper).
fn resolve_shape_via_engine(pptx_bytes: &[u8], part_name: &str, shape_id: ObjectId) -> Shape {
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

    fn find(nodes: &[ShapeNode], shape_id: ObjectId) -> Option<Shape> {
        for node in nodes {
            match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                    return Some(s.clone())
                }
                ShapeNode::Group(g) => {
                    if let Some(found) = find(&g.children, shape_id) {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
        None
    }
    find(&lifted.tree.shapes, shape_id)
        .expect("target shape still present (at any p:grpSp depth) after the edit")
}

/// All of one paragraph's own run texts, in document order -- the main
/// assertion shape almost every test below needs ("the run list now
/// reads exactly this").
fn run_texts(shape: &Shape, paragraph_index: usize) -> Vec<String> {
    shape
        .body
        .as_ref()
        .expect("shape has a text body")
        .paragraphs[paragraph_index]
        .runs
        .iter()
        .map(|r| r.text.clone())
        .collect()
}

/// The target part's raw, freshly-re-emitted bytes as a UTF-8 string --
/// used by the tests that check BYTE ORDER (not just the lifted model's
/// own run list), since [`xenon_model::tree::Paragraph::unknown`] does not
/// surface `a:endParaRPr` as a typed, positioned field the lifted model
/// could otherwise assert against directly.
fn edited_part_xml(pptx_bytes: &[u8], part_name: &str) -> String {
    let opc_limits = OpcLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &XmlLimits::default())
        .expect("edited bytes must open");
    String::from_utf8_lossy(package.part(part_name).expect("part present").bytes()).into_owned()
}

/// The byte span of exactly ONE `p:sp`'s own content, identified by its
/// `p:cNvPr@id`, from that attribute through the shape's own closing
/// `</p:sp>` -- every byte-order assertion below must scope to this (not
/// the whole multi-shape `xml` string) since `SLIDE_RUNLIST_XML` itself
/// deliberately authors several OTHER shapes with their own `a:r`/
/// `a:endParaRPr` elements (`id="3"`/`"5"`/`"6"`/`"7"`/`"9"`) -- a plain
/// whole-document `str::find` would silently match an unrelated, earlier
/// or later shape's own element instead of the one actually under test.
/// None of this file's own fixture shapes nest a `p:sp` inside another
/// `p:sp` (only `p:grpSp` ever nests one), so the first `</p:sp>` after
/// the `cNvPr@id` match is always this shape's own closing tag, never a
/// nested one's.
fn shape_span(xml: &str, cnvpr_id: u32) -> &str {
    let marker = format!("cNvPr id=\"{cnvpr_id}\" ");
    let start = xml
        .find(&marker)
        .unwrap_or_else(|| panic!("shape id {cnvpr_id} not found in: {xml}"));
    let rel_end = xml[start..]
        .find("</p:sp>")
        .unwrap_or_else(|| panic!("no closing </p:sp> after shape id {cnvpr_id} in: {xml}"));
    &xml[start..start + rel_end]
}

// --------------------------------------------------------------- insert

#[test]
fn insert_run_in_the_middle_of_a_three_run_paragraph() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "NEW".into())
        .expect("insert must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "NEW", "Two", "Three"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_at_the_very_start_of_a_paragraph() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "NEW".into())
        .expect("insert must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["NEW", "One", "Two", "Three"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_appended_after_the_last_run_when_there_is_no_trailing_bag_content() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 3, "NEW".into())
        .expect("insert must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "Two", "Three", "NEW"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// **The critical regression case.** `id="3"`'s own fixture paragraph is
/// exactly the real-world shape `corpus/00_smoke/ascii-text.pptx`/
/// `one-title.pptx` both actually author: one run, then a trailing
/// `a:endParaRPr` -- confirmed by inspecting those real files before
/// writing this fixture, not assumed. Appending a new run AFTER the only
/// existing one must not sandwich `a:endParaRPr` between them: this test
/// checks both the LIFTED model's own run list (the append happened) AND
/// the raw re-emitted XML byte order (`a:endParaRPr` genuinely trails
/// every run, ECMA-376 `CT_TextParagraph` conformance, not merely "some
/// run resolves").
///
/// Proved red-then-green by hand during development
/// (`emit_paragraph_with_appended_run`'s own trailing-bag-content
/// partition temporarily deleted, this exact test failing with
/// `a:endParaRPr` byte-positioned BEFORE the new run's own `<a:t>NEW`,
/// confirming the predicted symptom, before restoring the fix).
#[test]
fn insert_run_appended_after_the_last_run_still_leaves_end_para_rpr_trailing() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    // Fixture precondition, checked live.
    let before = resolve_shape_via_engine(&original, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&before, 0), vec!["Solo"], "fixture precondition");

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "NEW".into())
        .expect("insert must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["Solo", "NEW"]);

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let span = shape_span(&xml, 3);
    let new_run_pos = span
        .find("<a:t>NEW</a:t>")
        .expect("the new run's own text must appear in the re-emitted XML");
    let end_para_rpr_pos = span
        .find("<a:endParaRPr")
        .expect("a:endParaRPr must still be present, not dropped");
    assert!(
        new_run_pos < end_para_rpr_pos,
        "the newly-appended run must precede a:endParaRPr, not follow it (ECMA-376 \
         CT_TextParagraph: endParaRPr, when present, is always the paragraph's trailing \
         child) -- got shape span: {span}"
    );
    // And no OTHER a:r appears after a:endParaRPr either, WITHIN THIS
    // SHAPE -- the general "endParaRPr genuinely trails every run"
    // property, not just this one new run.
    assert!(
        !span[end_para_rpr_pos..].contains("<a:r>"),
        "no a:r may appear after a:endParaRPr -- got shape span: {span}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_into_a_paragraph_with_zero_runs_still_leaves_end_para_rpr_trailing() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let before = resolve_shape_via_engine(&original, SLIDE_PART, shape_id);
    assert!(
        run_texts(&before, 0).is_empty(),
        "fixture precondition: zero runs"
    );

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "First".into())
        .expect("insert at index 0 into an empty paragraph must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["First"]);

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let span = shape_span(&xml, 4);
    let new_run_pos = span.find("<a:t>First</a:t>").expect("new run present");
    let end_para_rpr_pos = span.find("<a:endParaRPr").expect("a:endParaRPr preserved");
    assert!(
        new_run_pos < end_para_rpr_pos,
        "the new (only) run must precede a:endParaRPr -- got shape span: {span}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_appended_after_the_last_run_preserves_a_ppr_and_leaves_end_para_rpr_trailing() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "Second".into())
        .expect("insert must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["Centered", "Second"]);
    assert_eq!(
        shape.body.as_ref().unwrap().paragraphs[0]
            .props
            .as_ref()
            .expect("a:pPr must survive the append")
            .align,
        Some(xenon_model::tree::AlignKind::Center),
    );

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let span = shape_span(&xml, 5);
    let new_run_pos = span.find("<a:t>Second</a:t>").expect("new run present");
    let end_para_rpr_pos = span.find("<a:endParaRPr").expect("a:endParaRPr preserved");
    assert!(new_run_pos < end_para_rpr_pos, "got shape span: {span}");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_nested_one_level_deep_inside_a_group() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "Deep".into())
        .expect("insert must succeed at any p:grpSp nesting depth");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["NestedText", "Deep"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_escapes_xml_special_characters() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    const TRICKY: &str = "1 < 2 & 3 > 0, she said \"hi\"";

    let edited =
        insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, TRICKY.to_string())
            .expect("insert must succeed even with XML-special characters in the text");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(
        run_texts(&shape, 0)[0],
        TRICKY,
        "the text must decode back to the exact original literal characters"
    );
}

#[test]
fn insert_run_empty_string_text_is_a_legal_run_not_an_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, String::new())
        .expect("an empty-text run is legal, not an error");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "", "Two", "Three"]);
}

#[test]
fn insert_run_rejects_c0_control_characters_before_even_opening_the_container() {
    // Deliberately NOT a valid .pptx (not even a ZIP) -- if this ever
    // reached the container-open step, it would fail with a
    // Container/Xml error instead of InvalidRunText, proving the text
    // check truly runs before pptx_bytes is opened at all.
    let garbage_bytes: &[u8] = b"not a zip file at all";
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = insert_run_and_reserialize(
        garbage_bytes,
        SLIDE_PART,
        shape_id,
        0,
        0,
        "bad\u{0}char".to_string(),
    );

    assert_eq!(
        result,
        Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
        })
    );
}

#[test]
fn insert_run_accepts_tab_lf_and_cr_unlike_other_c0_controls() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        "tab\tlf\nc\rr".to_string(),
    )
    .expect("tab/LF/CR are legal XML 1.0 Char content, not rejected");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0)[0], "tab\tlf\nc\rr");
}

#[test]
fn insert_run_rejects_an_at_run_index_past_the_end_as_a_named_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 4, "x".into());

    assert_eq!(
        result,
        Err(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index: 0,
            run_index: 4,
        })
    );
}

#[test]
fn insert_run_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_runlist_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = insert_run_and_reserialize(&original, SLIDE_PART, bogus_id, 0, 0, "x".into());

    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus_id }));
}

#[test]
fn insert_run_out_of_range_paragraph_index_is_a_clean_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 5, 0, "x".into());

    assert_eq!(
        result,
        Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index: 5,
        })
    );
}

#[test]
fn insert_run_leaves_sibling_shapes_and_every_other_part_untouched() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let sibling_before = run_texts(
        &resolve_shape_via_engine(&original, SLIDE_PART, sibling_id),
        0,
    );

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "NEW".into())
        .expect("insert must succeed");

    let sibling_after = run_texts(
        &resolve_shape_via_engine(&edited, SLIDE_PART, sibling_id),
        0,
    );
    assert_eq!(sibling_before, sibling_after);

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_run_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "NEW".into())
        .expect("insert must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_RUNLIST_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_RUNLIST_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte"
    );
}

/// **Round-trip usability proof**: the newly-inserted run must be a
/// genuinely first-class, addressable member of the model -- concretely
/// proved by successfully layering an EXISTING, independent write
/// primitive on top of it, against `(shape_id, paragraph_index,
/// at_run_index)`, on the RESULT bytes of the insert call (not the
/// original bytes -- the new run does not exist there). Mirrors the exact
/// discipline `tests/edit.rs`'s own
/// `add_shape_then_set_run_text_and_reserialize_succeeds_against_the_returned_id`
/// already established for `add_shape_and_reserialize`'s own returned id.
///
/// Uses [`set_run_text_and_reserialize`], not
/// [`set_run_style_and_reserialize`] -- a freshly-inserted run deliberately
/// carries no `a:rPr` at all (this task's own stated shape), and
/// `set_run_style_and_reserialize` requires one
/// ([`EditError::RunHasNoProperties`]); `set_run_text_and_reserialize`
/// does not (confirmed live below: this call would fail with
/// `RunHasNoProperties` otherwise -- checked by hand during development,
/// the same red-then-green discipline this file's own trailing-`a:endParaRPr`
/// test documents).
#[test]
fn insert_run_then_set_run_text_and_reserialize_succeeds_against_the_new_position() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let inserted = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 3, "NEW".into())
        .expect("insert must succeed");

    // Fixture precondition, checked live: the freshly-inserted run DOES
    // carry an `a:rPr` now (an empty one -- `emit::synthesize_new_run_xml`),
    // which is what makes it styleable as well as re-typeable. This
    // assertion used to state the opposite and was the reason
    // `set_run_style_and_reserialize` could not be composed with an insert
    // at all; it is inverted rather than deleted so the fixture's shape
    // stays pinned in whichever direction is true.
    let before = resolve_shape_via_engine(&inserted, SLIDE_PART, shape_id);
    assert!(
        before.body.as_ref().unwrap().paragraphs[0].runs[3]
            .r_pr
            .is_some(),
        "fixture precondition: a freshly-inserted run carries an empty a:rPr"
    );

    let retyped = set_run_text_and_reserialize(&inserted, SLIDE_PART, shape_id, 0, 3, "Retyped")
        .expect(
            "set_run_text_and_reserialize must succeed against the freshly-inserted run's own \
             (paragraph_index, at_run_index) position -- concrete proof it is a real, \
             addressable member of the model, not merely bytes that happen to parse",
        );

    let shape = resolve_shape_via_engine(&retyped, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "Two", "Three", "Retyped"]);
}

// --------------------------------------------------------------- delete

#[test]
fn delete_run_removes_the_middle_run() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1)
        .expect("delete must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "Three"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_removes_the_first_run() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("delete must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["Two", "Three"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_removes_the_last_run() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 2)
        .expect("delete must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "Two"]);
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Deleting a paragraph's own LAST remaining run is legal per ECMA-376
/// `CT_TextParagraph`'s own `(EG_TextRun)*` group (`minOccurs="0"`), and
/// the paragraph's own `a:endParaRPr` (untyped, `Paragraph::unknown`) must
/// survive -- proving [`xenon_xml::emit::emit_children`]'s own documented
/// anchor-degradation ("an entry anchored to a deleted sibling joins the
/// flush point of the nearest surviving predecessor") does the whole job
/// unaided for a deletion, unlike the append-side of insertion.
#[test]
fn delete_run_down_to_zero_runs_preserves_a_trailing_end_para_rpr() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("deleting the only/last run in a paragraph must be legal");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(run_texts(&shape, 0).is_empty());

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let span = shape_span(&xml, 3);
    assert!(
        span.contains("<a:endParaRPr"),
        "a:endParaRPr must survive a delete-to-zero -- got shape span: {span}"
    );
    assert!(
        !span.contains("<a:t>Solo</a:t>"),
        "the deleted run's own text must genuinely be gone -- got shape span: {span}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_down_to_zero_runs_on_a_paragraph_with_no_end_para_rpr() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("deleting the only run must be legal even with no trailing a:endParaRPr");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(run_texts(&shape, 0).is_empty());
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_preserves_a_ppr_and_a_trailing_end_para_rpr() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("delete must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(run_texts(&shape, 0).is_empty());
    assert_eq!(
        shape.body.as_ref().unwrap().paragraphs[0]
            .props
            .as_ref()
            .expect("a:pPr must survive")
            .align,
        Some(xenon_model::tree::AlignKind::Center),
    );

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let span = shape_span(&xml, 5);
    assert!(span.contains("<a:endParaRPr"), "got shape span: {span}");
}

#[test]
fn delete_run_nested_one_level_deep_inside_a_group() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("delete must succeed at any p:grpSp nesting depth");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(run_texts(&shape, 0).is_empty());
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_rejects_an_out_of_range_run_index_as_a_named_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 3);

    assert_eq!(
        result,
        Err(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index: 0,
            run_index: 3,
        })
    );
}

#[test]
fn delete_run_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_runlist_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = delete_run_and_reserialize(&original, SLIDE_PART, bogus_id, 0, 0);

    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus_id }));
}

#[test]
fn delete_run_out_of_range_paragraph_index_is_a_clean_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 5, 0);

    assert_eq!(
        result,
        Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index: 5,
        })
    );
}

#[test]
fn delete_run_leaves_sibling_shapes_and_every_other_part_untouched() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let sibling_before = run_texts(
        &resolve_shape_via_engine(&original, SLIDE_PART, sibling_id),
        0,
    );

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1)
        .expect("delete must succeed");

    let sibling_after = run_texts(
        &resolve_shape_via_engine(&edited, SLIDE_PART, sibling_id),
        0,
    );
    assert_eq!(sibling_before, sibling_after);

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_run_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0)
        .expect("delete must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_RUNLIST_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_RUNLIST_XML's own first line is its declaration");
    assert!(edited_part_bytes.starts_with(original_declaration));
}

/// Composability: insert a run, then delete that exact run back out --
/// the paragraph's own run list must read identically to before either
/// call (not asserting whole-file byte identity, since re-emission is not
/// guaranteed idempotent byte-for-byte through two separate splice/delete
/// passes -- only that the MODEL's own observable run list round-trips).
#[test]
fn insert_then_delete_the_same_run_round_trips_the_run_list() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let inserted = insert_run_and_reserialize(&original, SLIDE_PART, shape_id, 0, 1, "NEW".into())
        .expect("insert must succeed");
    let round_tripped = delete_run_and_reserialize(&inserted, SLIDE_PART, shape_id, 0, 1)
        .expect("delete must succeed");

    let shape = resolve_shape_via_engine(&round_tripped, SLIDE_PART, shape_id);
    assert_eq!(run_texts(&shape, 0), vec!["One", "Two", "Three"]);
}

// -------------------------------------------------- unknown part identity

#[test]
fn insert_run_unknown_part_name_is_a_clean_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = insert_run_and_reserialize(
        &original,
        "/ppt/slides/slide99.xml",
        shape_id,
        0,
        0,
        "x".into(),
    );

    assert_eq!(
        result,
        Err(EditError::PartNotFound {
            name: "/ppt/slides/slide99.xml".to_string(),
        })
    );
}

#[test]
fn delete_run_unknown_part_name_is_a_clean_error() {
    let original = tiny_pkg_with_runlist_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = delete_run_and_reserialize(&original, "/ppt/slides/slide99.xml", shape_id, 0, 0);

    assert_eq!(
        result,
        Err(EditError::PartNotFound {
            name: "/ppt/slides/slide99.xml".to_string(),
        })
    );
}
