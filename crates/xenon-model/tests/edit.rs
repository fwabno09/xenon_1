//! Unit + synthetic round-trip tests for the engine's first-ever
//! "mutate a value, then re-save a valid .pptx" primitive:
//! `xenon_model::tree::RunProps::{set_solid_fill_rgb, set_bold, set_italic,
//! set_underline, set_underline_kind}` (the setters, in isolation) and
//! `xenon_model::edit::{set_run_color_and_reserialize,
//! set_run_style_and_reserialize, set_run_text_and_reserialize,
//! set_shape_transform_and_reserialize}` (the standalone first-slice
//! orchestrators — see that module's own doc comment for its explicit,
//! narrow scope statement).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::{
    add_shape_and_reserialize, set_run_color_and_reserialize, set_run_style_and_reserialize,
    set_run_text_and_reserialize, set_shape_transform_and_reserialize, EditError, NewShapeKind,
    NewShapeSpec, RunStyleEdit, ShapeTransformEdit,
};
use xenon_model::index::ModelIndex;
use xenon_model::lift::lift_part;
use xenon_model::loss::detect_losses;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{
    ChildRef, ColorSpec, ColorValue, RunProps, Shape, ShapeNode, UnderlineKind, UnknownBag, Xfrm,
};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ------------------------------------------------------- setter unit tests

fn bare_run_props(at_node: usize) -> RunProps {
    RunProps {
        sz_centipt: None,
        bold: None,
        italic: None,
        underline: None,
        strike: None,
        tracking_centipt: None,
        baseline_pct1000: None,
        caps: None,
        lang: None,
        alt_lang: None,
        latin: None,
        ea: None,
        cs: None,
        color: None,
        highlight: None,
        hlink_rel: None,
        unknown_attrs: Vec::new(),
        unknown: UnknownBag::default(),
        at: ChildRef {
            ordinal: 0,
            node: at_node,
        },
    }
}

#[test]
fn set_solid_fill_rgb_inserts_fresh_when_color_was_none() {
    let mut props = bare_run_props(7);
    let rpr_at = props.at;
    assert!(props.color.is_none(), "fixture precondition");

    props.set_solid_fill_rgb(0x25, 0x95, 0xDD);

    let color = props.color.as_ref().expect("color must now be Some");
    assert_eq!(color.value, ColorValue::Srgb("2595DD".to_string()));
    assert_eq!(
        color.at, rpr_at,
        "no prior captured position to preserve: the setter's own doc \
         comment says this filler is the parent a:rPr's own ChildRef"
    );
}

#[test]
fn set_solid_fill_rgb_replaces_existing_color_preserving_its_captured_position() {
    let mut props = bare_run_props(7);
    let original_at = ChildRef {
        ordinal: 3,
        node: 99,
    };
    props.color = Some(ColorSpec {
        value: ColorValue::Scheme("accent1".to_string()),
        at: original_at,
    });

    props.set_solid_fill_rgb(0x00, 0xFF, 0x10);

    let color = props.color.as_ref().expect("color stays Some");
    assert_eq!(color.value, ColorValue::Srgb("00FF10".to_string()));
    assert_eq!(
        color.at, original_at,
        "an existing color's captured ordinal/node must be preserved, not reset"
    );
}

#[test]
fn set_solid_fill_rgb_hex_is_uppercase_and_zero_padded_per_channel() {
    let mut black = bare_run_props(1);
    black.set_solid_fill_rgb(0, 0, 0);
    assert_eq!(
        black.color.unwrap().value,
        ColorValue::Srgb("000000".to_string())
    );

    let mut white = bare_run_props(1);
    white.set_solid_fill_rgb(255, 255, 255);
    assert_eq!(
        white.color.unwrap().value,
        ColorValue::Srgb("FFFFFF".to_string())
    );

    let mut mixed = bare_run_props(1);
    mixed.set_solid_fill_rgb(1, 10, 255);
    assert_eq!(
        mixed.color.unwrap().value,
        ColorValue::Srgb("010AFF".to_string()),
        "single-digit channels must still be two hex digits (01, 0A)"
    );
}

#[test]
fn set_bold_sets_some_true_and_some_false() {
    let mut props = bare_run_props(7);
    assert!(props.bold.is_none(), "fixture precondition");

    props.set_bold(true);
    assert_eq!(props.bold, Some(true));

    props.set_bold(false);
    assert_eq!(
        props.bold,
        Some(false),
        "set_bold(false) must be an explicit Some(false), not None"
    );
}

#[test]
fn set_italic_sets_some_true_and_some_false() {
    let mut props = bare_run_props(7);
    assert!(props.italic.is_none(), "fixture precondition");

    props.set_italic(true);
    assert_eq!(props.italic, Some(true));

    props.set_italic(false);
    assert_eq!(
        props.italic,
        Some(false),
        "set_italic(false) must be an explicit Some(false), not None"
    );
}

#[test]
fn set_underline_kind_sets_the_exact_variant_given() {
    let mut props = bare_run_props(7);
    props.set_underline_kind(UnderlineKind::WavyDouble);
    assert_eq!(props.underline, Some(UnderlineKind::WavyDouble));
    props.set_underline_kind(UnderlineKind::DotDashHeavy);
    assert_eq!(props.underline, Some(UnderlineKind::DotDashHeavy));
}

#[test]
fn set_size_centipt_sets_some_value_when_in_range() {
    let mut props = bare_run_props(7);
    assert!(props.sz_centipt.is_none(), "fixture precondition");

    let ok = props.set_size_centipt(4400);
    assert!(ok, "4400 (44pt) is well inside the legal range");
    assert_eq!(props.sz_centipt, Some(4400));
}

#[test]
fn set_size_centipt_accepts_both_range_endpoints() {
    let mut low = bare_run_props(7);
    assert!(
        low.set_size_centipt(100),
        "100 centipt (1pt) is the ECMA ST_TextFontSize lower bound, must be accepted"
    );
    assert_eq!(low.sz_centipt, Some(100));

    let mut high = bare_run_props(7);
    assert!(
        high.set_size_centipt(400_000),
        "400_000 centipt (4000pt) is the ECMA ST_TextFontSize upper bound, must be accepted"
    );
    assert_eq!(high.sz_centipt, Some(400_000));
}

#[test]
fn set_size_centipt_rejects_out_of_range_values_and_leaves_the_field_untouched() {
    let mut too_low = bare_run_props(7);
    too_low.sz_centipt = Some(1800);
    assert!(
        !too_low.set_size_centipt(99),
        "99 centipt is just below the 100 lower bound, must be rejected"
    );
    assert_eq!(
        too_low.sz_centipt,
        Some(1800),
        "a rejected value must leave sz_centipt exactly as it was, not cleared or clamped"
    );

    let mut too_high = bare_run_props(7);
    too_high.sz_centipt = Some(1800);
    assert!(
        !too_high.set_size_centipt(400_001),
        "400_001 centipt is just above the 400_000 upper bound, must be rejected"
    );
    assert_eq!(too_high.sz_centipt, Some(1800));

    let mut negative = bare_run_props(7);
    assert!(
        !negative.set_size_centipt(-100),
        "a negative size is nonsensical and must be rejected, not written as malformed XML"
    );
    assert_eq!(negative.sz_centipt, None);

    let mut zero = bare_run_props(7);
    assert!(
        !zero.set_size_centipt(0),
        "zero is below the 100 lower bound"
    );
    assert_eq!(zero.sz_centipt, None);
}

#[test]
fn set_underline_true_maps_to_single_false_maps_to_explicit_none_kind() {
    let mut props = bare_run_props(7);
    assert!(props.underline.is_none(), "fixture precondition");

    props.set_underline(true);
    assert_eq!(
        props.underline,
        Some(UnderlineKind::Single),
        "the simple on/off convenience form's \"on\" case must be UnderlineKind::Single"
    );

    props.set_underline(false);
    assert_eq!(
        props.underline,
        Some(UnderlineKind::None),
        "set_underline(false) must be an explicit Some(UnderlineKind::None) (@u=\"none\"), \
         not simply clearing the field back to None/absent -- consistent with set_bold(false)/\
         set_italic(false) both writing an explicit Some(false) rather than clearing"
    );
}

// --------------------------------------------------- synthetic fixture pptx

/// The smallest-package-that-opens hand-built ZIP pattern this crate's own
/// `tests/package_read.rs` already establishes (Stored, method 0 —
/// compression method is irrelevant to what's under test here).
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

/// Slide 1: shape `cNvPr id="2"` has one run with an *already-authored*
/// `a:solidFill/a:srgbClr val="112233"` (the "replace" path); shape
/// `cNvPr id="3"` has one run with a self-closing `<a:rPr lang="en-US"/>`
/// and no color at all (the "insert absent" path — self-closing-tag
/// conversion, [`xenon_model::emit`]'s own trickiest case). A root-level
/// `p:clrMapOvr` after `p:cSld` exercises the root `UnknownBag` on the
/// re-emitted part too (not just the shape-tree levels).
const SLIDE1_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:rPr><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="TextBox 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>World</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE1_XML),
    ])
}

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

/// Every part other than `edited_part` must be byte-identical (compressed
/// bytes, method, and CRC32 all untouched) between `before` and `after` —
/// the "every other byte in the file unchanged" half of the mission.
///
/// Delegates to `xenon_model::loss::detect_losses` (SPEC-03 Algorithm
/// IO-A4, the zero-silent-loss detector) rather than re-implementing this
/// check a second time — the exact "build detect_losses first and have
/// this helper delegate to it" direction the loss-detector task took,
/// keeping exactly one "are the other parts untouched" mechanism in this
/// crate going forward. `target: None, applied_ops: &[]` means
/// `detect_losses` never explains anything WITHIN `edited_part` itself
/// (every delta there lands in `unexplained` too, since this helper has no
/// single shape/run identity to offer across the many different kinds of
/// edits its call sites make) — harmless here, since this helper only
/// ever asserts about rows whose own `part` is NOT `edited_part`.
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
/// (`Package::open` + `lift_part`) — the verification oracle the mission
/// calls for, not a special-cased check of our own writer's output.
fn resolve_run_color_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
    run_index: usize,
) -> ColorValue {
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
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .runs[run_index]
        .r_pr
        .as_ref()
        .expect("run still has rPr")
        .color
        .as_ref()
        .expect("run now has a color")
        .value
        .clone()
}

#[test]
fn round_trip_replaces_an_already_authored_color() {
    let original = tiny_pkg_with_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        set_run_color_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, (0x25, 0x95, 0xDD))
            .expect("edit must succeed");

    let color = resolve_run_color_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(color, ColorValue::Srgb("2595DD".to_string()));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_inserts_a_fresh_color_converting_the_self_closing_rpr() {
    let original = tiny_pkg_with_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_run_color_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, (0, 255, 16))
        .expect("edit must succeed");

    let color = resolve_run_color_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(color, ColorValue::Srgb("00FF10".to_string()));

    // The untouched sibling shape (id 2), inside the *same* edited part,
    // must resolve exactly as it did originally.
    let sibling_color = resolve_run_color_via_engine(
        &edited,
        SLIDE_PART,
        ObjectId::derive_shape(SLIDE_PART, 2),
        0,
        0,
    );
    assert_eq!(sibling_color, ColorValue::Srgb("112233".to_string()));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Regression test for a real bug found by adversarial review: earlier
/// versions of `xenon_model::emit::emit_edited_part` built the edited
/// part's bytes purely from the root element's own span outward,
/// silently dropping the XML declaration (and any other document-level
/// prolog/epilog content) — `RawTree::top_level` tracks these as
/// siblings of the root element, never captured into `LiftedPart` at
/// all (capture only walks the root *element's* own children). SPEC-03
/// IO-REQ-7 (amended v1.7, App K B.5) requires "declaration as read" as
/// part of a dirty part's own canonical form, so this is a real
/// conformance bug, not a cosmetic one — confirmed by extracting and
/// byte-comparing the edited part directly, not just checking that it
/// still parses (a declaration-less part still parses fine, which is
/// exactly how this bug hid from every earlier test).
#[test]
fn round_trip_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        set_run_color_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, (0x25, 0x95, 0xDD))
            .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE1_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE1_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

/// The insert-when-absent path's own trickiest case: a run whose
/// `a:rPr` already has OTHER typed children (`a:latin`/`a:cs`) besides
/// the missing color -- a real, adversarial-review-flagged test-
/// coverage gap (the original two round-trip tests only exercised a
/// bare/self-closing `a:rPr`). `a:rPr`'s own ECMA child order fixes
/// the fill-choice slot (where `a:solidFill` belongs) *before*
/// `latin`/`ea`/`cs`/`highlight` -- this proves the freshly-inserted
/// element lands there, not appended after (which would be schema-
/// invalid), by resolving the edited part through the engine's own
/// real read path and confirming BOTH the new color AND the untouched
/// `a:latin`/`a:cs` typeface names survive the edit correctly.
#[test]
fn round_trip_inserts_solid_fill_before_existing_latin_and_cs_siblings_in_schema_order() {
    const SLIDE_WITH_TYPEFACE_SIBLINGS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:latin typeface="Consolas"/><a:cs typeface="Consolas"/></a:rPr><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

    let original = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_WITH_TYPEFACE_SIBLINGS),
    ]);
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        set_run_color_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, (0x25, 0x95, 0xDD))
            .expect("edit must succeed even with other a:rPr typed siblings present");

    let color = resolve_run_color_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(color, ColorValue::Srgb("2595DD".to_string()));

    // Confirm a:latin/a:cs themselves still lift correctly (proves the
    // splice didn't corrupt or drop them) via the same real read path.
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(&edited, &opc_limits, &xml_limits).expect("edited bytes must open");
    let part = package.part(SLIDE_PART).expect("part present");
    let tree = RawTree::parse(part.bytes(), &xml_limits).expect("part parses as XML");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("still shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.id == shape_id => Some(s),
            _ => None,
        })
        .expect("target shape still present");
    let r_pr = shape.body.as_ref().unwrap().paragraphs[0].runs[0]
        .r_pr
        .as_ref()
        .expect("run still has rPr");
    assert_eq!(
        r_pr.latin.as_ref().map(|f| f.typeface.as_str()),
        Some("Consolas"),
        "a:latin must survive the splice unchanged"
    );
    assert_eq!(
        r_pr.cs.as_ref().map(|f| f.typeface.as_str()),
        Some("Consolas"),
        "a:cs must survive the splice unchanged"
    );
}

#[test]
fn unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);
    let result = set_run_color_and_reserialize(&original, SLIDE_PART, bogus_id, 0, 0, (1, 2, 3));
    assert!(result.is_err(), "an unknown shape id must error, not panic");
}

#[test]
fn out_of_range_run_index_is_a_clean_error() {
    let original = tiny_pkg_with_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let result = set_run_color_and_reserialize(&original, SLIDE_PART, shape_id, 0, 99, (1, 2, 3));
    assert!(result.is_err(), "an out-of-range run_index must error");
}

// ------------------------------------------- combined-style round trip tests

/// A slide with several one-run shapes, each set up to exercise one
/// distinct combinable-style scenario: `id="2"` bold from an `a:rPr` with
/// no `b` attribute at all (fresh-attribute insert); `id="3"` bold from an
/// already-authored `b="0"` (flip existing value, in place); `id="4"`
/// italic-alone from a bare self-closing `a:rPr`; `id="5"` underline-alone,
/// same shape; `id="6"` all three (bold+italic+underline) in one call,
/// same shape; `id="7"` an already-authored color (`a:solidFill val=
/// "112233"`) alongside bold+italic in one call (color + b/i splice
/// together); `id="8"` an already-authored `b="1"` toggled back to
/// `false`; `id="9"` size-alone from a bare self-closing `a:rPr` with no
/// `sz` attribute at all (fresh-attribute insert, the size counterpart of
/// `id="2"`'s bold case); `id="10"` size-alone from an already-authored
/// `sz="1200"` (flip existing value in place, the size counterpart of
/// `id="3"`'s bold case); `id="11"` an already-authored color (`a:solidFill
/// val="445566"`) alongside size+bold+italic+underline all in one call (the
/// size counterpart of `id="7"`'s color+bold+italic case, now with every
/// combinable field set at once).
const SLIDE_STYLE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="BoldFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>BoldFresh</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="BoldFlip"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" b="0" dirty="0"/><a:t>BoldFlip</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Italic"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Italic</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="Underline"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Underline</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="AllThree"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>AllThree</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="ColorBoldItalic"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:rPr><a:t>ColorBoldItalic</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="ToggleOff"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" b="1" dirty="0"/><a:t>ToggleOff</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="SizeFresh"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>SizeFresh</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="10" name="SizeFlip"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" sz="1200" dirty="0"/><a:t>SizeFlip</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="11" name="AllFive"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:rPr><a:t>AllFive</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_style_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_STYLE_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, same oracle
/// [`resolve_run_color_via_engine`] already uses) and return the target
/// run's own complete, freshly-lifted [`RunProps`] -- so a test can check
/// any combination of `.color`/`.bold`/`.italic`/`.underline` against one
/// real re-lift, not a special-cased check of this writer's own output.
fn resolve_run_props_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
    run_index: usize,
) -> RunProps {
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
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .runs[run_index]
        .r_pr
        .clone()
        .expect("run still has rPr")
}

#[test]
fn round_trip_sets_bold_on_a_run_with_no_b_attribute_at_all() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.bold, Some(true));
    assert_eq!(r_pr.italic, None, "italic must stay untouched (None)");
    assert_eq!(r_pr.underline, None, "underline must stay untouched (None)");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_flips_an_already_authored_b_zero_to_true_in_place() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.bold, Some(true));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_sets_italic_alone() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            italic: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.italic, Some(true));
    assert_eq!(r_pr.bold, None, "bold must stay untouched (None)");
    assert_eq!(r_pr.underline, None, "underline must stay untouched (None)");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_sets_underline_alone() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.underline, Some(UnderlineKind::Single));
    assert_eq!(r_pr.bold, None, "bold must stay untouched (None)");
    assert_eq!(r_pr.italic, None, "italic must stay untouched (None)");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_sets_bold_italic_underline_simultaneously_in_one_call() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.bold, Some(true));
    assert_eq!(r_pr.italic, Some(true));
    assert_eq!(r_pr.underline, Some(UnderlineKind::Single));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_combines_color_bold_and_italic_in_one_call() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((0x00, 0xAA, 0xBB)),
            bold: Some(true),
            italic: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        r_pr.color.map(|c| c.value),
        Some(ColorValue::Srgb("00AABB".to_string())),
        "the already-authored color (112233) must be replaced by the new one"
    );
    assert_eq!(r_pr.bold, Some(true));
    assert_eq!(r_pr.italic, Some(true));
    assert_eq!(
        r_pr.underline, None,
        "underline was never part of this edit -- must stay untouched (None)"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_toggles_an_already_true_bold_back_to_false() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 8);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(false),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        r_pr.bold,
        Some(false),
        "toggling an already-true b back off must resolve to an explicit \
         Some(false) (b=\"0\"), not None (attribute removed) -- consistent \
         with RunProps::set_bold's own documented design choice"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Editing one shape's run must not perturb any OTHER shape's own run on
/// the SAME edited part -- [`assert_only_named_part_changed`] only proves
/// every part *other than* the edited one is untouched; this proves the
/// splice is precisely scoped *within* the edited part too, the same
/// sibling-shape check `round_trip_inserts_a_fresh_color_converting_the_self_closing_rpr`
/// already established for the color-only feature.
#[test]
fn round_trip_style_edit_leaves_sibling_shapes_on_the_same_part_untouched() {
    let original = tiny_pkg_with_style_slide();
    let target_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    for sibling_cnvpr_id in [2u32, 3, 4, 5, 7, 8] {
        let sibling_id = ObjectId::derive_shape(SLIDE_PART, sibling_cnvpr_id);
        let before = resolve_run_props_via_engine(&original, SLIDE_PART, sibling_id, 0, 0);
        let after = resolve_run_props_via_engine(&edited, SLIDE_PART, sibling_id, 0, 0);
        assert_eq!(
            before, after,
            "sibling shape (cNvPr id {sibling_cnvpr_id}) must resolve identically \
             before and after an edit targeting a completely different shape"
        );
    }
}

#[test]
fn round_trip_style_edit_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_STYLE_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_STYLE_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

// ---------------------------------------------- size-specific round trip tests

#[test]
fn round_trip_sets_size_on_a_run_with_no_sz_attribute_at_all() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            size_centipt: Some(3600),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.sz_centipt, Some(3600));
    assert_eq!(r_pr.bold, None, "bold must stay untouched (None)");
    assert_eq!(r_pr.italic, None, "italic must stay untouched (None)");
    assert_eq!(r_pr.underline, None, "underline must stay untouched (None)");
    assert_eq!(r_pr.color, None, "color must stay untouched (None)");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_flips_an_already_authored_sz_value_in_place() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 10);

    // Fixture precondition: this shape's run really does already author
    // sz="1200" before the edit (checked live, not just asserted in a
    // comment -- same discipline `real_file_edit_sets_bold_italic_
    // underline_together_and_resolves_and_renders_the_change` uses).
    let before = resolve_run_props_via_engine(&original, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(before.sz_centipt, Some(1200), "fixture precondition");

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            size_centipt: Some(5400),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        r_pr.sz_centipt,
        Some(5400),
        "an already-authored sz must be flipped in place to the new value"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_combines_size_color_bold_italic_and_underline_in_one_call() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((0x77, 0x88, 0x99)),
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            size_centipt: Some(6600),
        },
    )
    .expect("edit must succeed");

    let r_pr = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(r_pr.sz_centipt, Some(6600));
    assert_eq!(
        r_pr.color.map(|c| c.value),
        Some(ColorValue::Srgb("778899".to_string())),
        "the already-authored color (445566) must be replaced by the new one"
    );
    assert_eq!(r_pr.bold, Some(true));
    assert_eq!(r_pr.italic, Some(true));
    assert_eq!(r_pr.underline, Some(UnderlineKind::Single));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_size_edit_leaves_sibling_shapes_on_the_same_part_untouched() {
    let original = tiny_pkg_with_style_slide();
    let target_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        target_id,
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((0x77, 0x88, 0x99)),
            bold: Some(true),
            italic: Some(true),
            underline: Some(true),
            size_centipt: Some(6600),
        },
    )
    .expect("edit must succeed");

    for sibling_cnvpr_id in [2u32, 3, 4, 5, 6, 7, 8, 9, 10] {
        let sibling_id = ObjectId::derive_shape(SLIDE_PART, sibling_cnvpr_id);
        let before = resolve_run_props_via_engine(&original, SLIDE_PART, sibling_id, 0, 0);
        let after = resolve_run_props_via_engine(&edited, SLIDE_PART, sibling_id, 0, 0);
        assert_eq!(
            before, after,
            "sibling shape (cNvPr id {sibling_cnvpr_id}) must resolve identically \
             before and after a size edit targeting a completely different shape"
        );
    }
}

#[test]
fn round_trip_size_edit_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            size_centipt: Some(3600),
            ..RunStyleEdit::default()
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_STYLE_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_STYLE_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn set_run_style_and_reserialize_rejects_an_out_of_range_size_as_a_named_error_before_writing_anything(
) {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let result = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            size_centipt: Some(400_001),
            ..RunStyleEdit::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::InvalidFontSize {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
            centipt: 400_001,
        }),
        "an out-of-range size must be a named error, not a panic or a silently clamped write"
    );

    // The run must resolve completely unaffected -- a rejected size must
    // not have been partially applied anywhere.
    let after = resolve_run_props_via_engine(&original, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(after.sz_centipt, None);
}

#[test]
fn set_run_style_and_reserialize_with_no_fields_set_is_a_named_error_not_a_silent_noop() {
    let original = tiny_pkg_with_style_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit::default(),
    );
    assert_eq!(
        result,
        Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
        }),
        "an all-None RunStyleEdit must be a named error, not a quiet Ok no-op"
    );
}

// ------------------------------------------- shape-transform round trip tests

/// A slide with several shapes, each set up to exercise one distinct
/// shape-transform scenario: `id="2"` an already-authored `a:xfrm` with
/// both `a:off`/`a:ext` (the "replace both" case); `id="3"` a `p:spPr`
/// with only `a:prstGeom` and NO `a:xfrm` at all (the "fresh insert" case
/// -- a real, common shape for placeholder shapes that inherit position
/// from their layout/master); `id="4"` an authored `a:xfrm` with both
/// `a:off`/`a:ext`, used to edit `a:ext` ALONE (independent touch-tracking:
/// `a:off`'s own original bytes must survive byte-for-byte); `id="5"` the
/// mirror case, used to edit `a:off` ALONE (`a:ext`'s own original bytes
/// must survive byte-for-byte); `id="6"` an untouched sibling with its own
/// real `a:xfrm`, used only to prove isolation; `id="7"` a `p:sp` with
/// `p:nvSpPr` but literally **no** `p:spPr` at all (schema-invalid --
/// ECMA-376 `CT_Shape` requires it -- but `lift_part` lifts it anyway with
/// `Shape::sp_pr: None` rather than rejecting the part outright, so this
/// fixture exercises the real, adversarial-input `EditError::ShapeHasNoSpPr`
/// path); `id="8"` an already-authored `a:xfrm` carrying its own `rot`/
/// `flipH` attributes (`rot="600000"`, `flipH="true"` -- the non-canonical
/// `"true"` spelling deliberately, not `"1"`, so a test can prove an
/// UNTOUCHED attribute's own original spelling survives byte-for-byte
/// rather than being renormalized) plus `a:off`/`a:ext`, used for the
/// rot/flipH/flipV attribute-edit family of tests.
const SLIDE_XFRM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="MoveResize"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="InsertFresh"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="TouchExtOnly"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="111" y="222"/><a:ext cx="333" cy="444"/></a:xfrm></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="TouchOffOnly"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="555" y="666"/><a:ext cx="777" cy="888"/></a:xfrm></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="Sibling"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="999" y="888"/><a:ext cx="777" cy="666"/></a:xfrm></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="NoSpPrAtAll"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="AlreadyRotatedAndFlipped"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="600000" flipH="true"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_xfrm_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XFRM_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, same oracle
/// [`resolve_run_props_via_engine`] already uses) and return the target
/// shape's own complete, freshly-lifted [`Xfrm`] -- so a test can check
/// resolved `off`/`ext` against one real re-lift, not a special-cased
/// check of this writer's own output.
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

#[test]
fn round_trip_shape_transform_replaces_authored_off_and_ext() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((1_000_000, 1_500_000)),
            ext: Some((2_000_000, 900_000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, 1_000_000);
    assert_eq!(xfrm.off_emu().y, 1_500_000);
    assert_eq!(xfrm.ext_emu().cx, 2_000_000);
    assert_eq!(xfrm.ext_emu().cy, 900_000);

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_inserts_a_fresh_xfrm_when_absent() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    // Fixture precondition, checked live: this shape really does start
    // with no a:xfrm at all.
    {
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        let package = Package::open(&original, &opc_limits, &xml_limits).expect("opens");
        let part = package.part(SLIDE_PART).expect("part present");
        let tree = RawTree::parse(part.bytes(), &xml_limits).expect("parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
            .expect("no E_INTERNAL")
            .expect("shape-bearing");
        let shape = lifted
            .tree
            .shapes
            .iter()
            .find_map(|n| match n {
                ShapeNode::Shape(s) if s.id == shape_id => Some(s),
                _ => None,
            })
            .expect("target shape present");
        assert!(
            shape.sp_pr.as_ref().expect("has spPr").xfrm.is_none(),
            "fixture precondition: shape 3 must start with no a:xfrm"
        );
    }

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((50_000, 60_000)),
            ext: Some((70_000, 80_000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, 50_000);
    assert_eq!(xfrm.off_emu().y, 60_000);
    assert_eq!(xfrm.ext_emu().cx, 70_000);
    assert_eq!(xfrm.ext_emu().cy, 80_000);
    assert_eq!(
        xfrm.rot_60kdeg, 0,
        "a freshly-synthesized xfrm must carry rot=0 (ECMA's own default)"
    );
    assert!(
        !xfrm.flip_h,
        "a freshly-synthesized xfrm must carry flipH=false"
    );
    assert!(
        !xfrm.flip_v,
        "a freshly-synthesized xfrm must carry flipV=false"
    );

    // The shape's own a:prstGeom sibling must survive the splice untouched
    // -- confirmed both through the real read path (still resolves as
    // p:spPr's own bag content, i.e. the shape still lifts cleanly with no
    // diagnostics) and directly in the edited part's raw bytes.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#),
        "the shape's own a:prstGeom must survive the fresh-xfrm-insert splice byte-for-byte"
    );

    // Regression guard: ECMA-376's CT_ShapeProperties fixes a:xfrm, when
    // present, as p:spPr's own *first* child -- xfrm?, (custGeom|
    // prstGeom)?, EG_FillProperties?, ln?, .... A freshly-synthesized
    // a:xfrm landing anywhere after a:prstGeom is schema-invalid output,
    // not merely a cosmetic ordering choice; presence-only checks (like
    // the `.contains()` assertion above) cannot catch this, only a
    // relative-position check can.
    //
    // Scoped to shape 3's own byte range specifically -- searching the
    // whole part's own string would false-positive-match shape 2's own
    // pre-existing, unrelated `<a:xfrm>` (a bare substring match on the
    // literal `<a:xfrm>` open tag also matches any OTHER shape's own
    // already-authored xfrm elsewhere in the document; this fixture's own
    // shape 2 has one that sorts earlier in the file than shape 3's own
    // content regardless of whether shape 3's own splice is correct or
    // not -- a real false-negative this exact test hit once already,
    // caught by proving the assertion trips on the known-buggy code
    // before trusting it).
    let shape3_start = edited_part_str
        .find(r#"name="InsertFresh""#)
        .expect("shape 3 must be present");
    let shape3_end = edited_part_str[shape3_start..]
        .find("</p:sp>")
        .map(|rel| shape3_start + rel)
        .expect("shape 3's own closing tag must be present");
    let shape3_region = &edited_part_str[shape3_start..shape3_end];
    let xfrm_pos = shape3_region
        .find("<a:xfrm>")
        .expect("shape 3's own freshly-inserted a:xfrm must be present");
    let prst_geom_pos = shape3_region
        .find(r#"<a:prstGeom prst="ellipse">"#)
        .expect("shape 3's own a:prstGeom must be present");
    assert!(
        xfrm_pos < prst_geom_pos,
        "within shape 3's own p:spPr, a:xfrm (byte {xfrm_pos}) must precede a:prstGeom \
         (byte {prst_geom_pos}) per ECMA-376 CT_ShapeProperties -- a:xfrm must be p:spPr's \
         own first child"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_touching_ext_alone_leaves_off_byte_identical() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: None,
            ext: Some((9_999, 8_888)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.ext_emu().cx, 9_999, "ext must be updated");
    assert_eq!(xfrm.ext_emu().cy, 8_888, "ext must be updated");
    assert_eq!(
        xfrm.off_emu().x,
        111,
        "off must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.off_emu().y,
        222,
        "off must resolve completely unchanged"
    );

    // Byte-exact proof, not just model-level: the original a:off element's
    // own exact source bytes must appear verbatim in the edited part.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(r#"<a:off x="111" y="222"/>"#),
        "a:off's own original bytes must survive an ext-only edit byte-for-byte"
    );
    assert!(
        !edited_part_str.contains(r#"cx="333""#),
        "the OLD ext value must no longer appear anywhere in the edited part"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_touching_off_alone_leaves_ext_byte_identical() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((1_111, 2_222)),
            ext: None,
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, 1_111, "off must be updated");
    assert_eq!(xfrm.off_emu().y, 2_222, "off must be updated");
    assert_eq!(
        xfrm.ext_emu().cx,
        777,
        "ext must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.ext_emu().cy,
        888,
        "ext must resolve completely unchanged"
    );

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(r#"<a:ext cx="777" cy="888"/>"#),
        "a:ext's own original bytes must survive an off-only edit byte-for-byte"
    );
    assert!(
        !edited_part_str.contains(r#"x="555""#),
        "the OLD off value must no longer appear anywhere in the edited part"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_leaves_sibling_shape_on_the_same_part_untouched() {
    let original = tiny_pkg_with_xfrm_slide();
    let target_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, sibling_id);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        target_id,
        ShapeTransformEdit {
            off: Some((1, 2)),
            ext: Some((3, 4)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let after = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, sibling_id);
    assert_eq!(
        before, after,
        "sibling shape (cNvPr id 6) must resolve identically before and after an edit \
         targeting a completely different shape"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((1_000_000, 1_500_000)),
            ext: Some((2_000_000, 900_000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_XFRM_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_XFRM_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

// ------------------------------------------- rot/flipH/flipV attribute edits

#[test]
fn round_trip_shape_transform_sets_rotation_alone_on_an_already_authored_xfrm() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(1_800_000), // 30 degrees
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.rot_60kdeg, 1_800_000, "rotation must be updated");
    assert!(
        !xfrm.flip_h && !xfrm.flip_v,
        "flipH/flipV must stay at their untouched ECMA default"
    );
    assert_eq!(
        xfrm.off_emu().x,
        100,
        "off must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.off_emu().y,
        200,
        "off must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.ext_emu().cx,
        300,
        "ext must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.ext_emu().cy,
        400,
        "ext must resolve completely unchanged"
    );

    // Byte-exact proof that a:off/a:ext's own original child-element bytes
    // survive completely untouched even though a:xfrm's own START TAG had
    // to be rebuilt for this edit (the new "rebuild start tag, reuse
    // content verbatim" combination this slice adds -- previously
    // xfrm_edit.attrs did not exist, so any shape-transform edit either
    // reused the WHOLE element (content-untouched case) or reused nothing
    // of a:xfrm's own tags at all (fresh-insert case); this is the first
    // case where the start tag is rebuilt while off/ext's own inner
    // elements are still copied verbatim from the source).
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(
            r#"<a:xfrm rot="1800000"><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm>"#
        ),
        "a:xfrm's own start tag must carry the new rot, its content must be byte-identical -- \
         got part bytes: {edited_part_str}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_sets_flip_h_and_flip_v_together() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            flip_h: Some(true),
            flip_v: Some(true),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(xfrm.flip_h, "flipH must be set");
    assert!(xfrm.flip_v, "flipV must be set");
    assert_eq!(xfrm.rot_60kdeg, 0, "rot must stay at its untouched default");
    assert_eq!(
        xfrm.off_emu().x,
        100,
        "off must resolve completely unchanged"
    );
    assert_eq!(
        xfrm.ext_emu().cx,
        300,
        "ext must resolve completely unchanged"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_touching_flip_v_alone_leaves_rot_and_flip_h_byte_identical() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 8);

    // Fixture precondition: shape 8 starts with rot="600000" flipH="true"
    // (the non-canonical "true" spelling, deliberately, not "1").
    let before = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert_eq!(before.rot_60kdeg, 600_000);
    assert!(before.flip_h);
    assert!(!before.flip_v);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            flip_v: Some(true),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert!(xfrm.flip_v, "flipV must be set");
    assert_eq!(
        xfrm.rot_60kdeg, 600_000,
        "rot must resolve completely unchanged"
    );
    assert!(
        xfrm.flip_h,
        "flipH must resolve completely unchanged (still true)"
    );

    // Byte-exact proof: the UNTOUCHED rot/flipH attributes must survive in
    // their own original spelling ("rot=\"600000\"", "flipH=\"true\"" --
    // not renormalized to a canonical form), with a freshly-appended
    // flipV="1" landing after them.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(r#"<a:xfrm rot="600000" flipH="true" flipV="1">"#),
        "rot/flipH must survive byte-for-byte in their own original spelling, with flipV \
         appended after them -- got part bytes: {edited_part_str}"
    );
    assert!(
        edited_part_str.contains(r#"<a:off x="10" y="20"/><a:ext cx="30" cy="40"/>"#),
        "a:off/a:ext content must survive this attribute-only edit byte-for-byte"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_inserts_a_fresh_xfrm_with_rotation_and_no_off_ext_at_all() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    // Fixture precondition, checked live (same as the off/ext fresh-insert
    // test above): shape 3 starts with no a:xfrm at all.
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    {
        let package = Package::open(&original, &opc_limits, &xml_limits).expect("opens");
        let part = package.part(SLIDE_PART).expect("part present");
        let tree = RawTree::parse(part.bytes(), &xml_limits).expect("parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
            .expect("no E_INTERNAL")
            .expect("shape-bearing");
        let shape = lifted
            .tree
            .shapes
            .iter()
            .find_map(|n| match n {
                ShapeNode::Shape(s) if s.id == shape_id => Some(s),
                _ => None,
            })
            .expect("target shape present");
        assert!(
            shape.sp_pr.as_ref().expect("has spPr").xfrm.is_none(),
            "fixture precondition: shape 3 must start with no a:xfrm"
        );
    }

    // Rotation ALONE -- no off/ext at all -- on a shape with no pre-existing
    // a:xfrm: exercises the fresh-insert branch's own content-can-be-empty
    // case (a:xfrm gains an attribute but no a:off/a:ext children).
    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            rot_60kdeg: Some(300_000),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.rot_60kdeg, 300_000, "rotation must be set");
    assert!(xfrm.off.is_none(), "no a:off must have been synthesized");
    assert!(xfrm.ext.is_none(), "no a:ext must have been synthesized");
    assert!(!xfrm.flip_h && !xfrm.flip_v, "flipH/flipV stay at default");

    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(r#"<a:xfrm rot="300000"></a:xfrm>"#),
        "a freshly-inserted, attribute-only a:xfrm must carry rot and no off/ext children -- \
         got part bytes: {edited_part_str}"
    );

    // Same ECMA CT_ShapeProperties ordering regression guard as the off/ext
    // fresh-insert test above -- a:xfrm must still land before a:prstGeom.
    let shape3_start = edited_part_str
        .find(r#"name="InsertFresh""#)
        .expect("shape 3 must be present");
    let shape3_end = edited_part_str[shape3_start..]
        .find("</p:sp>")
        .map(|rel| shape3_start + rel)
        .expect("shape 3's own closing tag must be present");
    let shape3_region = &edited_part_str[shape3_start..shape3_end];
    let xfrm_pos = shape3_region
        .find(r#"<a:xfrm rot="300000">"#)
        .expect("shape 3's own freshly-inserted a:xfrm must be present");
    let prst_geom_pos = shape3_region
        .find(r#"<a:prstGeom prst="ellipse">"#)
        .expect("shape 3's own a:prstGeom must be present");
    assert!(
        xfrm_pos < prst_geom_pos,
        "a:xfrm (byte {xfrm_pos}) must precede a:prstGeom (byte {prst_geom_pos})"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_transform_combines_off_ext_and_rotation_on_a_fresh_xfrm() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((5_000, 6_000)),
            ext: Some((7_000, 8_000)),
            rot_60kdeg: Some(21_000_000),
            flip_h: Some(true),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("edit must succeed");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, 5_000);
    assert_eq!(xfrm.off_emu().y, 6_000);
    assert_eq!(xfrm.ext_emu().cx, 7_000);
    assert_eq!(xfrm.ext_emu().cy, 8_000);
    assert_eq!(xfrm.rot_60kdeg, 21_000_000);
    assert!(xfrm.flip_h);
    assert!(!xfrm.flip_v, "flipV must stay at its untouched default");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_shape_transform_and_reserialize_rejects_a_negative_extent_before_writing_anything() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: None,
            ext: Some((-1, 500)),
            ..ShapeTransformEdit::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::InvalidExtent {
            shape_id,
            cx: -1,
            cy: 500,
        }),
        "a negative extent must be a named error, not a panic or a silently written malformed value"
    );

    // The shape must resolve completely unaffected -- a rejected extent
    // must not have been partially applied anywhere.
    let after = resolve_shape_xfrm_via_engine(&original, SLIDE_PART, shape_id);
    assert_eq!(after.off_emu().x, 100);
    assert_eq!(after.off_emu().y, 200);
    assert_eq!(after.ext_emu().cx, 300);
    assert_eq!(after.ext_emu().cy, 400);
}

#[test]
fn round_trip_shape_transform_accepts_a_negative_off_unlike_the_rejected_negative_extent() {
    // a:off's x/y are ECMA-376 ST_Coordinate -- signed; a shape may
    // legitimately be authored partially off the slide's own top/left
    // edge. This is the deliberate asymmetry with a:ext's own
    // ST_PositiveCoordinate rejection above -- Xfrm::set_off is
    // infallible by construction (no range check at all), unlike the
    // fallible Xfrm::set_ext. Pinned here so the two setters' own
    // opposite postures can never silently invert into each other.
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((-500_000, -12_345)),
            ext: None,
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a negative a:off must be accepted, not rejected");

    let xfrm = resolve_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, -500_000);
    assert_eq!(xfrm.off_emu().y, -12_345);
    // ext was never touched by this edit -- must survive byte-identical.
    assert_eq!(xfrm.ext_emu().cx, 300);
    assert_eq!(xfrm.ext_emu().cy, 400);
}

#[test]
fn set_shape_transform_and_reserialize_with_no_fields_set_is_a_named_error_not_a_silent_noop() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit::default(),
    );
    assert_eq!(
        result,
        Err(EditError::NoTransformChangeRequested { shape_id }),
        "an all-None ShapeTransformEdit must be a named error, not a quiet Ok no-op"
    );
}

#[test]
fn set_shape_transform_and_reserialize_rejects_a_shape_with_no_sppr_at_all() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let result = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((1, 2)),
            ext: None,
            ..ShapeTransformEdit::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::ShapeHasNoSpPr { shape_id }),
        "a shape with no p:spPr at all must be a named error, not a panic or a synthesized p:spPr"
    );
}

#[test]
fn set_shape_transform_and_reserialize_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_xfrm_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        bogus_id,
        ShapeTransformEdit {
            off: Some((1, 2)),
            ext: None,
            ..ShapeTransformEdit::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::ShapeNotFound { shape_id: bogus_id }),
        "an unknown shape id must error, not panic"
    );
}

// ------------------------------------------------ run-text round trip tests

/// A slide with several shapes, each set up to exercise one distinct
/// run-TEXT scenario: `id="2"` an already-authored, non-empty `<a:t>Hello</a:t>`
/// (the "replace an existing value" case); `id="3"` a self-closing `<a:t/>`
/// (empty text) sibling of an already-authored `a:rPr` (the "expand a
/// self-closing a:t" case — [`wrap_element`]'s own trickiest conversion,
/// proven for this new content type too); `id="4"` an `a:r` with **no
/// `a:rPr` at all** (the exact case `emit_run`'s old hard
/// `run.r_pr.as_ref()?` requirement would have broken — the single most
/// important regression-shaped fixture this file's own run-text suite
/// adds); `id="5"` an already-authored non-empty `a:t`, used to set text to
/// the EMPTY STRING; `id="6"` an already-authored `a:t`, used for the
/// escaping suite (`&`/`<`/`>` plus a literal `&lt;` sequence); `id="7"` an
/// untouched sibling, used only to prove isolation; `id="8"` an `a:rPr`
/// with **no `a:t` child element at all** (unlike `id="3"`'s self-closing-
/// but-present `a:t` — this one has none whatsoever), the genuine
/// `TextEdit::Inserted` path, a real, schema-legal case
/// (`CT_RegularTextRun`'s own `t` is `minOccurs="0"`) beyond this task's
/// own required list but adversarially worth covering since it is the one
/// `TextEdit` variant none of the other fixtures below exercise; `id="9"`
/// an already-authored `a:t`, used for the C0-control-character rejection
/// and the tab/LF/CR acceptance suite.
const SLIDE_TEXT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="ReplaceNonEmpty"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="SelfClosingEmptyT"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t/></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="NoRPrAtAll"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>World</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="SetToEmpty"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>WasReal</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="EscapeMe"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Plain</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="Sibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>SiblingText</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="RPrNoTAtAll"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="ControlChars"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Placeholder</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_text_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_TEXT_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, same oracle every other
/// `resolve_*_via_engine` helper in this file already uses) and return the
/// target run's own freshly-lifted [`xenon_model::tree::Run::text`] -- so a
/// test can check the resolved text against one real re-lift, not a
/// special-cased check of this writer's own output.
fn resolve_run_text_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
    run_index: usize,
) -> String {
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
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .runs[run_index]
        .text
        .clone()
}

#[test]
fn round_trip_replaces_an_already_authored_non_empty_text() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "Goodbye")
        .expect("edit must succeed");

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "Goodbye");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_replaces_a_self_closing_empty_a_t_with_real_text() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    // Fixture precondition, checked live: this run really does start with
    // empty ("" via a self-closing <a:t/>) text before the edit.
    let before = resolve_run_text_via_engine(&original, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(before, "", "fixture precondition");

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "Now Real")
        .expect("edit must succeed");

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "Now Real");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_sets_text_on_a_run_with_no_a_rpr_at_all() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "New World Order")
            .expect(
                "edit must succeed even though this run has no a:rPr at all -- \
             the exact regression emit_run's old run.r_pr.as_ref()? requirement would have hit",
            );

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "New World Order");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_sets_text_to_the_empty_string_on_a_run_that_previously_had_real_text() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let before = resolve_run_text_via_engine(&original, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(before, "WasReal", "fixture precondition");

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "")
        .expect("setting text to the empty string is a legitimate edit, not an error");

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        text, "",
        "the run must round-trip as empty text, not as no a:t at all"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Beyond this task's own required fixture list: the genuine
/// `TextEdit::Inserted` path (`a:t` entirely absent, not merely
/// self-closing) -- see [`SLIDE_TEXT_XML`]'s own doc comment for why
/// `id="8"` is worth covering even though it wasn't explicitly named.
#[test]
fn round_trip_inserts_a_fresh_a_t_when_the_run_has_none_at_all() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 8);

    // Fixture precondition, checked live: this run's a:rPr really is
    // present but a:t is genuinely absent (not merely self-closing/empty)
    // before the edit.
    {
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        let package = Package::open(&original, &opc_limits, &xml_limits).expect("opens");
        let part = package.part(SLIDE_PART).expect("part present");
        let tree = RawTree::parse(part.bytes(), &xml_limits).expect("parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
            .expect("no E_INTERNAL")
            .expect("shape-bearing");
        let shape = lifted
            .tree
            .shapes
            .iter()
            .find_map(|n| match n {
                ShapeNode::Shape(s) if s.id == shape_id => Some(s),
                _ => None,
            })
            .expect("target shape present");
        let run = &shape.body.as_ref().expect("has body").paragraphs[0].runs[0];
        assert!(run.r_pr.is_some(), "fixture precondition: a:rPr present");
        assert!(
            run.t.is_none(),
            "fixture precondition: a:t genuinely absent"
        );
        assert_eq!(run.text, "", "fixture precondition: cached text is empty");
    }

    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "Freshly Inserted")
            .expect("edit must succeed");

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "Freshly Inserted");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// The caller's own Rust string literally contains the four characters
/// ampersand, `l`, `t`, semicolon (`&lt;`) as PART OF THE INTENDED TEXT --
/// not a pre-escaped entity -- alongside bare `&`/`<`/`>`. After
/// round-tripping through escape-on-write ([`xenon_xml::text::escape_text`])
/// then decode-via-`element_text`-on-read (the real engine read path, via
/// [`resolve_run_text_via_engine`]), the exact same literal characters must
/// survive -- proving neither double-escaping (`&lt;` becoming `&amp;lt;`
/// then decoding back to `&lt;` the STRING rather than `<` the character)
/// nor under-escaping (a raw `&` reaching the XML unescaped, corrupting the
/// document) occurred.
#[test]
fn round_trip_escapes_ampersand_lt_gt_and_a_literal_entity_like_sequence_without_double_escaping() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    const NEW_TEXT: &str = "A & B < C > D and a literal &lt; sequence, not a real entity";

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, NEW_TEXT)
        .expect("edit must succeed");

    // Byte-level proof first: the edited part's own raw bytes must
    // actually contain the escaped form, never a raw '&'/'<'/'>' inside
    // a:t's own content.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str
            .contains("A &amp; B &lt; C &gt; D and a literal &amp;lt; sequence, not a real entity"),
        "expected the escaped form on the wire (single escaping of the caller's own literal \
         '&lt;' sequence into '&amp;lt;'), got: {edited_part_str}"
    );

    // Model-level proof: decoding it back through the real read path must
    // reproduce the exact original literal characters.
    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        text, NEW_TEXT,
        "the run's own text must decode back to the exact original literal characters"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_run_text_and_reserialize_rejects_c0_control_characters_before_writing_anything() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    // '\u{1}' (a plain C0 control char) and '\u{B}' (vertical tab) are both
    // in the illegal range -- neither tab/LF/CR nor any printable
    // character.
    for bad in ["contains \u{1} here", "contains \u{B} (vertical tab) here"] {
        let result = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, bad);
        assert_eq!(
            result,
            Err(EditError::InvalidRunText {
                shape_id,
                paragraph_index: 0,
                run_index: 0,
            }),
            "a C0 control character (other than tab/LF/CR) must be a named error, not a panic \
             or a silently written malformed document -- input was {bad:?}"
        );
    }

    // The run must resolve completely unaffected -- a rejected value must
    // not have been partially applied anywhere.
    let after = resolve_run_text_via_engine(&original, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(after, "Placeholder");
}

#[test]
fn set_run_text_and_reserialize_accepts_tab_lf_and_cr_unlike_other_c0_controls() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    // Tab (\u{9}), LF (\u{A}), and CR (\u{D}) are the three explicit
    // exceptions XML 1.0's own Char production carves out of the C0
    // range -- each must be ACCEPTED, not rejected, proving the boundary
    // is exactly right, not overly broad.
    const WITH_CONTROLS: &str = "line one\twith a tab\nline two\rline three";

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, WITH_CONTROLS)
        .expect("tab/LF/CR must be accepted, not rejected");

    let text = resolve_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        text, WITH_CONTROLS,
        "tab/LF/CR must round-trip exactly, unmodified"
    );
}

#[test]
fn round_trip_text_edit_leaves_sibling_shape_on_the_same_part_untouched() {
    let original = tiny_pkg_with_text_slide();
    let target_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let before = resolve_run_text_via_engine(&original, SLIDE_PART, sibling_id, 0, 0);
    assert_eq!(before, "SiblingText", "fixture precondition");

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, target_id, 0, 0, "Changed")
        .expect("edit must succeed");

    let after = resolve_run_text_via_engine(&edited, SLIDE_PART, sibling_id, 0, 0);
    assert_eq!(
        before, after,
        "sibling shape (cNvPr id 7) must resolve identically before and after an edit \
         targeting a completely different shape"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_text_edit_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "Goodbye")
        .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_TEXT_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_TEXT_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn set_run_text_and_reserialize_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_text_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_run_text_and_reserialize(&original, SLIDE_PART, bogus_id, 0, 0, "x");
    assert_eq!(
        result,
        Err(EditError::ShapeNotFound { shape_id: bogus_id }),
        "an unknown shape id must error, not panic"
    );
}

#[test]
fn set_run_text_and_reserialize_out_of_range_run_index_is_a_clean_error() {
    let original = tiny_pkg_with_text_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 99, "x");
    assert_eq!(
        result,
        Err(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index: 0,
            run_index: 99,
        }),
        "an out-of-range run_index must error, not panic"
    );
}

// ---------------------------------------- group-nested shape round trip tests
//
// The fixture and tests below prove the reach this task adds: all four
// existing edit kinds (run-style, run-text, shape-transform -- run-color
// is a thin wrapper over run-style, already exercised above) can now
// target a `p:sp` nested inside a `p:grpSp`, at any depth, not just a
// top-level shape. Every test above this section is completely
// unmodified by this task -- confirmed by running the pre-existing suite
// before making any of these additions.

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`) and return the shape node at
/// `shape_id`, AT ANY `p:grpSp` NESTING DEPTH -- via [`ModelIndex`]
/// (`xenon_model::index`), the same recursive id-to-node lookup this
/// crate already establishes elsewhere (`ModelIndex::build`'s own `walk`
/// helper), rather than the flat top-level-only `find_map` every resolver
/// helper above this section uses (every test before this section only
/// ever targets a top-level shape). Returns an owned, cloned
/// [`ShapeNode`] ([`ShapeNode`] is `Clone`) so the caller isn't tied to
/// this function's own local `lifted`/`package`/`tree` temporaries.
fn resolve_shape_node_at_any_depth(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> ShapeNode {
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
    let index = ModelIndex::build(&lifted);
    index
        .get(shape_id)
        .unwrap_or_else(|| {
            panic!("shape {shape_id:?} must still be present after the edit, at any group depth")
        })
        .clone()
}

fn resolve_nested_run_props_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
    run_index: usize,
) -> RunProps {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, shape_id);
    let ShapeNode::Shape(shape) = &node else {
        panic!("shape {shape_id:?}: expected ShapeNode::Shape, got a different variant");
    };
    shape
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .runs[run_index]
        .r_pr
        .clone()
        .expect("run still has rPr")
}

fn resolve_nested_run_text_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
    run_index: usize,
) -> String {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, shape_id);
    let ShapeNode::Shape(shape) = &node else {
        panic!("shape {shape_id:?}: expected ShapeNode::Shape, got a different variant");
    };
    shape
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .runs[run_index]
        .text
        .clone()
}

fn resolve_nested_shape_xfrm_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Xfrm {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, shape_id);
    let ShapeNode::Shape(shape) = &node else {
        panic!("shape {shape_id:?}: expected ShapeNode::Shape, got a different variant");
    };
    shape
        .sp_pr
        .as_ref()
        .expect("shape still has p:spPr")
        .xfrm
        .clone()
        .expect("shape still has a:xfrm")
}

/// A slide proving the group-nested reach this task adds:
///
/// - `id="2"` `TopSibling`: a plain top-level shape, OUTSIDE any group --
///   proves an edit targeting something nested doesn't disturb a sibling
///   that was never inside a group at all.
/// - `id="10"` `OuterGroup` (`p:grpSp`), containing:
///   - `id="11"` `NestedTarget`: ONE level deep -- a real, already-
///     authored `a:solidFill` color, real text, and a real `a:xfrm` with
///     `a:off`/`a:ext`, so the SAME shape can be independently targeted by
///     a run-style edit, a run-text edit, AND a shape-transform edit
///     (three separate tests below, each starting fresh from this same
///     original fixture bytes).
///   - `id="12"` `NestedSibling`: one level deep, in the SAME group as the
///     target -- proves a sibling INSIDE the group survives untouched.
///   - `id="13"` `InnerGroup` (`p:grpSp` nested inside `OuterGroup` --
///     TWO levels deep), containing:
///     - `id="14"` `DeepTarget`: two levels deep -- proves the recursion
///       genuinely goes more than one level, not a single hardcoded extra
///       one.
/// - `id="20"` `SiblingGroup` (`p:grpSp`), a sibling GROUP entirely (not
///   an ancestor of the edit target at all), containing its own real
///   shape `id="21"` `SiblingGroupShape` -- proves an entire sibling
///   group's own real content survives byte-for-byte untouched.
const SLIDE_GROUP_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TopSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></a:rPr><a:t>TopSibling</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="OuterGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="11" name="NestedTarget"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1000" y="2000"/><a:ext cx="3000" cy="4000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:rPr><a:t>NestedTarget</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="NestedSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>NestedSibling</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="13" name="InnerGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="14" name="DeepTarget"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>DeepTarget</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:grpSp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="SiblingGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="21" name="SiblingGroupShape"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>SiblingGroupShape</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_group_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_GROUP_XML),
    ])
}

#[test]
fn round_trip_group_nested_one_level_deep_run_style_edit_sets_color_and_bold() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited = set_run_style_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        RunStyleEdit {
            color_rgb: Some((0xAB, 0xCD, 0xEF)),
            bold: Some(true),
            ..RunStyleEdit::default()
        },
    )
    .expect("a run-style edit on a shape one p:grpSp level deep must succeed");

    let r_pr = resolve_nested_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(
        r_pr.color.map(|c| c.value),
        Some(ColorValue::Srgb("ABCDEF".to_string()))
    );
    assert_eq!(r_pr.bold, Some(true));

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_group_nested_one_level_deep_run_text_edit() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "NestedTargetChanged")
            .expect("a run-text edit on a shape one p:grpSp level deep must succeed");

    let text = resolve_nested_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "NestedTargetChanged");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_group_nested_one_level_deep_shape_transform_edit() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited = set_shape_transform_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeTransformEdit {
            off: Some((555_000, 666_000)),
            ext: Some((777_000, 888_000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect("a shape-transform edit on a shape one p:grpSp level deep must succeed");

    let xfrm = resolve_nested_shape_xfrm_via_engine(&edited, SLIDE_PART, shape_id);
    assert_eq!(xfrm.off_emu().x, 555_000);
    assert_eq!(xfrm.off_emu().y, 666_000);
    assert_eq!(xfrm.ext_emu().cx, 777_000);
    assert_eq!(xfrm.ext_emu().cy, 888_000);

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// The critical test proving GENUINE recursion, not a single hardcoded
/// extra level: `id="14"` sits inside `p:grpSp id="13"`, itself nested
/// inside `p:grpSp id="10"` -- TWO levels of group nesting between the
/// target and `p:spTree`.
#[test]
fn round_trip_group_nested_two_levels_deep_run_text_edit_proves_genuine_recursion() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 14);

    let edited =
        set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "DeepTargetChanged")
            .expect(
                "a run-text edit on a shape TWO p:grpSp levels deep must succeed -- proving \
                 genuine recursion, not a single hardcoded extra level",
            );

    let text = resolve_nested_run_text_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert_eq!(text, "DeepTargetChanged");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Proves all three "survives byte-for-byte untouched" categories the
/// task calls for in one edit, targeting the one-level-deep shape: a
/// sibling shape OUTSIDE the group entirely (`id="2"`), a sibling shape
/// INSIDE the same group but not the edit target (`id="12"`), and an
/// entire sibling GROUP with its own real content (`id="20"`/`id="21"`).
/// Both `assert_only_named_part_changed` (every OTHER package part
/// untouched) and direct byte-content checks against the one edited part
/// (every OTHER region of that SAME part untouched) are used, matching
/// this file's own established double-proof style.
#[test]
fn round_trip_group_nested_edit_leaves_every_kind_of_sibling_untouched() {
    let original = tiny_pkg_with_group_slide();
    let target_id = ObjectId::derive_shape(SLIDE_PART, 11);
    let top_level_sibling_id = ObjectId::derive_shape(SLIDE_PART, 2);
    let same_group_sibling_id = ObjectId::derive_shape(SLIDE_PART, 12);
    let sibling_group_shape_id = ObjectId::derive_shape(SLIDE_PART, 21);

    let before_top =
        resolve_nested_run_text_via_engine(&original, SLIDE_PART, top_level_sibling_id, 0, 0);
    let before_same_group =
        resolve_nested_run_text_via_engine(&original, SLIDE_PART, same_group_sibling_id, 0, 0);
    let before_sibling_group =
        resolve_nested_run_text_via_engine(&original, SLIDE_PART, sibling_group_shape_id, 0, 0);

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, target_id, 0, 0, "Changed")
        .expect("edit must succeed");

    let after_top =
        resolve_nested_run_text_via_engine(&edited, SLIDE_PART, top_level_sibling_id, 0, 0);
    assert_eq!(
        before_top, after_top,
        "top-level sibling (outside any group) must resolve unchanged"
    );
    let after_same_group =
        resolve_nested_run_text_via_engine(&edited, SLIDE_PART, same_group_sibling_id, 0, 0);
    assert_eq!(
        before_same_group, after_same_group,
        "sibling shape inside the same group, not the edit target, must resolve unchanged"
    );
    let after_sibling_group =
        resolve_nested_run_text_via_engine(&edited, SLIDE_PART, sibling_group_shape_id, 0, 0);
    assert_eq!(
        before_sibling_group, after_sibling_group,
        "shape inside an entirely separate sibling group must resolve unchanged"
    );

    // Direct byte-content proof, not just re-lift equivalence: each
    // sibling's own exact original span (copied verbatim from
    // SLIDE_GROUP_XML above) must appear in the edited part.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);
    assert!(
        edited_part_str.contains(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="TopSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></a:rPr><a:t>TopSibling</a:t></a:r></a:p></p:txBody></p:sp>"#
        ),
        "the top-level sibling's own original bytes must survive byte-for-byte"
    );
    assert!(
        edited_part_str.contains(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="12" name="NestedSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>NestedSibling</a:t></a:r></a:p></p:txBody></p:sp>"#
        ),
        "the sibling shape inside the same group must survive byte-for-byte"
    );
    assert!(
        edited_part_str.contains(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="SiblingGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="21" name="SiblingGroupShape"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>SiblingGroupShape</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp>"#
        ),
        "the entire sibling GROUP's own original bytes must survive byte-for-byte"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Same "re-verify on new descent code" discipline every prior write-
/// primitive extension in this file has repeated
/// ([`round_trip_preserves_the_parts_own_xml_declaration_byte_for_byte`]/
/// [`round_trip_shape_transform_preserves_the_parts_own_xml_declaration_byte_for_byte`]/
/// [`round_trip_text_edit_preserves_the_parts_own_xml_declaration_byte_for_byte`]),
/// applied here to the group-recursion splice path specifically.
#[test]
fn round_trip_group_nested_edit_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let edited = set_run_text_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, "Changed")
        .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_GROUP_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_GROUP_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML \
         declaration, byte for byte -- got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

// ---------------------------------------------- add-shape round trip tests
//
// `xenon_model::edit::add_shape_and_reserialize` -- this crate's first-ever
// CREATE primitive (every write primitive tested above this section only
// ever MUTATES a shape/run that already exists). Every test above this
// section is completely unaffected by this addition.

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`) and return the TOP-LEVEL [`Shape`] at
/// `shape_id`, owned -- this section's own counterpart of
/// [`resolve_shape_xfrm_via_engine`]/[`resolve_run_props_via_engine`],
/// returning the whole [`Shape`] rather than one narrow projection, since
/// add-shape tests routinely need to check several independent fields
/// (`cnvpr_id`, `name`, `sp_pr`, `body`) against the same one real
/// re-lift. Top-level `find_map` only -- correct here since every shape
/// [`add_shape_and_reserialize`] creates is a new TOP-LEVEL `p:spTree`
/// child by its own stated v1 scope, never nested.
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
        .expect("part must still be shape-bearing after add_shape_and_reserialize");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.id == shape_id => Some(s.clone()),
            _ => None,
        })
        .expect(
            "target shape present at the TOP LEVEL after add_shape_and_reserialize -- this is \
             the concrete proof the new shape is a genuinely first-class, addressable member of \
             the model, not merely bytes that happen to parse",
        )
}

/// Scans a shape's own `p:spPr` bag for its `a:prstGeom` entry and pulls
/// out `@prst` verbatim -- `a:prstGeom` is not in this crate's own P0
/// typed subset ([`crate::shape_kind`] equivalent lives in `xenon-core`,
/// not reachable from this test crate), so this is a small, local,
/// test-only re-derivation of the same "scan the already-captured bag"
/// approach, not a reuse of production code.
fn sp_pr_prst(shape: &Shape) -> String {
    let bag = &shape
        .sp_pr
        .as_ref()
        .expect("shape must have p:spPr")
        .unknown;
    let entry = bag
        .entries()
        .iter()
        .find(|e| String::from_utf8_lossy(&e.bytes).starts_with("<a:prstGeom"))
        .expect("shape's p:spPr bag must contain a:prstGeom");
    let text = String::from_utf8_lossy(&entry.bytes).into_owned();
    let start = text.find("prst=\"").expect("a:prstGeom has a prst attr") + "prst=\"".len();
    let end = start + text[start..].find('"').expect("prst attr value is closed");
    text[start..end].to_string()
}

fn minimal_new_shape_spec() -> NewShapeSpec {
    NewShapeSpec {
        kind: NewShapeKind::Rectangle,
        off: (0, 0),
        ext: (1, 1),
        text: None,
        name: None,
    }
}

/// **Core create-path proof.** `tiny_pkg_with_slide()`'s own fixture
/// (defined near the top of this file) already authors two real shapes,
/// `cNvPr id="2"` ("TextBox 1") and `id="3"` ("TextBox 2") -- so the
/// correct minted id here is deterministically `4`, checked exactly
/// below, not merely "some new id".
///
/// This is the one test in this section proved red-then-green by hand
/// during development (CLAUDE.md's own standing discipline): with
/// `emit_sp_tree_with_appended_shape`'s own `items.push(RawTypedChild {
/// ordinal: None, bytes: new_shape_bytes })` line temporarily commented
/// out, this exact test failed with the exact expected symptom -- the
/// `resolve_shape_via_engine` call below panicking with its own "target
/// shape present at the TOP LEVEL" `.expect(..)` message, because
/// `add_shape_and_reserialize` still returned `Ok` (the append call
/// itself is infallible) with a NEW id that simply never appears anywhere
/// in the re-emitted bytes -- not a compile error, not some unrelated
/// failure, precisely the "claims to have added a shape but didn't"
/// symptom this test exists to catch. Restoring that one line made this
/// test (and every other test in this section) pass.
#[test]
fn add_shape_inserts_a_new_top_level_shape_that_is_findable_and_correct_afterward() {
    let original = tiny_pkg_with_slide();

    let spec = NewShapeSpec {
        kind: NewShapeKind::TextBox,
        off: (100, 200),
        ext: (300, 400),
        text: Some("Hello New Shape".to_string()),
        name: None,
    };

    let (edited, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, spec).expect("add_shape must succeed");

    assert_eq!(
        new_id,
        ObjectId::derive_shape(SLIDE_PART, 4),
        "the fixture's own existing max cNvPr id is 3 (shapes 2 and 3), so the minted id \
         must be strictly greater: 4"
    );

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(shape.cnvpr_id, 4);
    assert_eq!(
        shape.name, "TextBox 4",
        "spec.name was None, so the PowerPoint-style auto-name must apply"
    );
    let xfrm = shape
        .sp_pr
        .as_ref()
        .expect("shape has p:spPr")
        .xfrm
        .as_ref()
        .expect("shape has a:xfrm");
    assert_eq!((xfrm.off_emu().x, xfrm.off_emu().y), (100, 200));
    assert_eq!((xfrm.ext_emu().cx, xfrm.ext_emu().cy), (300, 400));
    assert_eq!(sp_pr_prst(&shape), "rect", "TextBox's own prstGeom is rect");
    let body = shape
        .body
        .as_ref()
        .expect("spec.text was Some, so p:txBody must be present");
    assert_eq!(body.paragraphs.len(), 1);
    assert_eq!(body.paragraphs[0].runs.len(), 1);
    assert_eq!(body.paragraphs[0].runs[0].text, "Hello New Shape");

    // The two PRE-EXISTING shapes must resolve completely unaffected --
    // the same sibling-isolation discipline every earlier section's own
    // "leaves siblings untouched" test already establishes.
    let sibling2 =
        resolve_shape_via_engine(&edited, SLIDE_PART, ObjectId::derive_shape(SLIDE_PART, 2));
    assert_eq!(sibling2.name, "TextBox 1");
    assert_eq!(sibling2.body.unwrap().paragraphs[0].runs[0].text, "Hello");
    let sibling3 =
        resolve_shape_via_engine(&edited, SLIDE_PART, ObjectId::derive_shape(SLIDE_PART, 3));
    assert_eq!(sibling3.name, "TextBox 2");
    assert_eq!(sibling3.body.unwrap().paragraphs[0].runs[0].text, "World");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn add_shape_mints_strictly_increasing_ids_across_two_sequential_calls() {
    let original = tiny_pkg_with_slide();
    let spec_with_text = |text: &str| NewShapeSpec {
        text: Some(text.to_string()),
        ..minimal_new_shape_spec()
    };

    let (once_edited, first_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, spec_with_text("First"))
            .expect("first add must succeed");
    let (twice_edited, second_id) =
        add_shape_and_reserialize(&once_edited, SLIDE_PART, spec_with_text("Second"))
            .expect("second add (against the FIRST call's own output bytes) must succeed");

    assert_ne!(
        first_id, second_id,
        "two sequential inserts must mint two DIFFERENT ids"
    );
    assert_eq!(first_id, ObjectId::derive_shape(SLIDE_PART, 4));
    assert_eq!(
        second_id,
        ObjectId::derive_shape(SLIDE_PART, 5),
        "the second call must see the FIRST call's own newly-inserted id 4 and mint \
         strictly past it, not repeat the same fixture-derived id 4 again"
    );

    // Both new shapes, plus both original shapes, must be simultaneously
    // present and correct in the final, twice-edited bytes.
    assert_eq!(
        resolve_shape_via_engine(&twice_edited, SLIDE_PART, first_id)
            .body
            .unwrap()
            .paragraphs[0]
            .runs[0]
            .text,
        "First"
    );
    assert_eq!(
        resolve_shape_via_engine(&twice_edited, SLIDE_PART, second_id)
            .body
            .unwrap()
            .paragraphs[0]
            .runs[0]
            .text,
        "Second"
    );
    assert_eq!(
        resolve_shape_via_engine(
            &twice_edited,
            SLIDE_PART,
            ObjectId::derive_shape(SLIDE_PART, 2)
        )
        .name,
        "TextBox 1"
    );
}

/// `tiny_pkg_with_group_slide()`'s own `SLIDE_GROUP_XML` fixture (defined
/// in the group-nested section above) already authors real,
/// non-contiguous `cNvPr` ids up to `21`, several of them NESTED inside
/// `p:grpSp` groups (ids `11`/`12`/`13`/`14` sit inside one group, `21`
/// inside another) -- while only THREE nodes sit at the tree's own TOP
/// level (`id=2`, plus the two groups themselves). A naive "count the
/// top-level shapes and add one" mint would produce `4` here -- far below
/// the real maximum and a real collision risk in a less contrived deck;
/// this proves the mint is instead derived from the TRUE maximum id
/// anywhere in the tree, at any nesting depth.
#[test]
fn add_shape_mint_picks_strictly_greater_than_every_existing_id_on_a_gappy_nested_fixture() {
    let original = tiny_pkg_with_group_slide();

    let (edited, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");

    assert_eq!(
        new_id,
        ObjectId::derive_shape(SLIDE_PART, 22),
        "must mint strictly greater than the true maximum id (21, nested inside a group), \
         not the top-level-shape-count-based 4"
    );
    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(shape.cnvpr_id, 22);
}

/// A slide whose `p:spTree` has ZERO shapes at all (`p:nvGrpSpPr`/
/// `p:grpSpPr` only) -- a rare but real case (a title-only layout with no
/// `p:sp` yet); this repo's own `corpus/00_smoke/minimal.pptx` and
/// `corpus/00_smoke/three-slides.pptx` are genuine, currently-tracked
/// examples with exactly this shape (checked directly before writing
/// [`mint_next_cnvpr_id`]'s own doc comment in `edit.rs`). This
/// synthetic fixture mirrors that exact real structure.
const SLIDE_EMPTY_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_empty_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_EMPTY_XML),
    ])
}

#[test]
fn add_shape_on_an_empty_shape_tree_mints_id_2_not_1() {
    let original = tiny_pkg_with_empty_slide();

    let (edited, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed against an empty (but valid) shape tree");

    assert_eq!(
        new_id,
        ObjectId::derive_shape(SLIDE_PART, 2),
        "id 1 is conventionally the tree root's own p:nvGrpSpPr/p:cNvPr -- the mint must \
         skip it and start real shapes at 2, matching every corpus/00_smoke fixture's own \
         real authored convention"
    );
    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(shape.cnvpr_id, 2);
}

/// **Round-trip usability proof (1/2)**: the shape this function creates
/// must be a genuinely first-class, addressable member of the model --
/// concretely proved by successfully layering an EXISTING, independent
/// write primitive ([`set_run_text_and_reserialize`]) on top of it,
/// against the id [`add_shape_and_reserialize`] itself returned, on the
/// RESULT bytes of the create call (not the original bytes -- the new
/// shape does not exist there).
#[test]
fn add_shape_then_set_run_text_and_reserialize_succeeds_against_the_returned_id() {
    let original = tiny_pkg_with_slide();

    let (created, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            kind: NewShapeKind::TextBox,
            off: (0, 0),
            ext: (500_000, 500_000),
            text: Some("Initial".to_string()),
            name: None,
        },
    )
    .expect("add must succeed");

    let retyped = set_run_text_and_reserialize(&created, SLIDE_PART, new_id, 0, 0, "Retyped")
        .expect(
            "set_run_text_and_reserialize must succeed against the freshly-created shape's own \
             returned ObjectId -- this is the concrete proof it is a real, addressable member \
             of the model, not just bytes that happen to parse",
        );

    let shape = resolve_shape_via_engine(&retyped, SLIDE_PART, new_id);
    assert_eq!(shape.body.unwrap().paragraphs[0].runs[0].text, "Retyped");
}

/// **Round-trip usability proof (2/2)**: same discipline as
/// [`add_shape_then_set_run_text_and_reserialize_succeeds_against_the_returned_id`],
/// this time layering [`set_shape_transform_and_reserialize`] (a
/// SHAPE-level primitive, not a run-level one) on top of the freshly
/// created shape.
#[test]
fn add_shape_then_set_shape_transform_and_reserialize_succeeds_against_the_returned_id() {
    let original = tiny_pkg_with_slide();

    let (created, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");

    let moved = set_shape_transform_and_reserialize(
        &created,
        SLIDE_PART,
        new_id,
        ShapeTransformEdit {
            off: Some((7_000_000, 8_000_000)),
            ext: Some((1_000_000, 2_000_000)),
            ..ShapeTransformEdit::default()
        },
    )
    .expect(
        "set_shape_transform_and_reserialize must succeed against the freshly-created shape's \
         own returned ObjectId",
    );

    let xfrm = resolve_shape_via_engine(&moved, SLIDE_PART, new_id)
        .sp_pr
        .unwrap()
        .xfrm
        .unwrap();
    assert_eq!((xfrm.off_emu().x, xfrm.off_emu().y), (7_000_000, 8_000_000));
    assert_eq!(
        (xfrm.ext_emu().cx, xfrm.ext_emu().cy),
        (1_000_000, 2_000_000)
    );
}

#[test]
fn add_shape_rejects_negative_extent_before_even_opening_the_container() {
    // Deliberately NOT a valid .pptx (not even a ZIP) -- if this ever
    // reached the container-open step, it would fail with a Container/Xml
    // error instead of InvalidShapeExtent, proving the extent check truly
    // runs before pptx_bytes is opened at all, the same earliest-possible
    // "reject before writing anything" point this module's own doc
    // comment already establishes as its standing discipline.
    let garbage_bytes: &[u8] = b"not a zip file at all";

    let result = add_shape_and_reserialize(
        garbage_bytes,
        SLIDE_PART,
        NewShapeSpec {
            ext: (-1, 100),
            ..minimal_new_shape_spec()
        },
    );

    assert_eq!(
        result,
        Err(EditError::InvalidShapeExtent { cx: -1, cy: 100 })
    );
}

#[test]
fn add_shape_rejects_negative_extent_on_a_real_package_and_mutates_nothing() {
    let original = tiny_pkg_with_slide();

    for bad_ext in [(-1, 100), (100, -1), (-5, -5)] {
        let result = add_shape_and_reserialize(
            &original,
            SLIDE_PART,
            NewShapeSpec {
                ext: bad_ext,
                ..minimal_new_shape_spec()
            },
        );
        assert_eq!(
            result,
            Err(EditError::InvalidShapeExtent {
                cx: bad_ext.0,
                cy: bad_ext.1
            })
        );
    }
}

#[test]
fn add_shape_rejects_a_c0_control_character_in_text() {
    let original = tiny_pkg_with_slide();

    let result = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            text: Some("bad \u{1} text".to_string()),
            ..minimal_new_shape_spec()
        },
    );

    assert_eq!(result, Err(EditError::InvalidShapeText));
}

#[test]
fn add_shape_rejects_a_c0_control_character_in_name() {
    let original = tiny_pkg_with_slide();

    let result = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            name: Some("bad \u{B} name".to_string()),
            ..minimal_new_shape_spec()
        },
    );

    assert_eq!(result, Err(EditError::InvalidShapeName));
}

#[test]
fn add_shape_accepts_tab_lf_and_cr_in_text_unlike_other_c0_controls() {
    let original = tiny_pkg_with_slide();

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            text: Some("line one\nline two\ttabbed".to_string()),
            ..minimal_new_shape_spec()
        },
    )
    .expect("tab/LF are legal XML 1.0 Char content, must not be rejected");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(
        shape.body.unwrap().paragraphs[0].runs[0].text,
        "line one\nline two\ttabbed"
    );
}

#[test]
fn add_shape_omits_txbody_entirely_when_text_is_none() {
    let original = tiny_pkg_with_slide();

    let (edited, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert!(
        shape.body.is_none(),
        "spec.text: None must omit p:txBody entirely, not synthesize an empty one"
    );
}

#[test]
fn add_shape_empty_string_text_is_a_legal_run_not_an_error_and_not_txbody_absent() {
    let original = tiny_pkg_with_slide();

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            text: Some(String::new()),
            ..minimal_new_shape_spec()
        },
    )
    .expect("Some(\"\") must be accepted, not treated as an error");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    let body = shape
        .body
        .expect("Some(\"\") is still Some -- p:txBody must be present, unlike the None case");
    assert_eq!(body.paragraphs[0].runs[0].text, "");
}

#[test]
fn add_shape_accepts_a_negative_off_since_a_shape_may_be_authored_partially_off_slide() {
    let original = tiny_pkg_with_slide();

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            off: (-500_000, -250_000),
            ..minimal_new_shape_spec()
        },
    )
    .expect("a negative a:off is legal ECMA ST_Coordinate, must not be rejected");

    let xfrm = resolve_shape_via_engine(&edited, SLIDE_PART, new_id)
        .sp_pr
        .unwrap()
        .xfrm
        .unwrap();
    assert_eq!((xfrm.off_emu().x, xfrm.off_emu().y), (-500_000, -250_000));
}

#[test]
fn add_shape_default_names_follow_the_powerpoint_convention_per_kind() {
    let original = tiny_pkg_with_slide();

    for (kind, expected_prefix) in [
        (NewShapeKind::TextBox, "TextBox "),
        (NewShapeKind::Rectangle, "Rectangle "),
        (NewShapeKind::Ellipse, "Oval "),
    ] {
        let (edited, new_id) = add_shape_and_reserialize(
            &original,
            SLIDE_PART,
            NewShapeSpec {
                kind,
                ..minimal_new_shape_spec()
            },
        )
        .expect("add must succeed");
        let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
        assert_eq!(
            shape.name,
            format!("{expected_prefix}4"),
            "kind {kind:?} must default-name with PowerPoint's own convention"
        );
    }
}

#[test]
fn add_shape_ellipse_kind_produces_ellipse_prstgeom_and_no_txbox_flag() {
    let original = tiny_pkg_with_slide();

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            kind: NewShapeKind::Ellipse,
            ..minimal_new_shape_spec()
        },
    )
    .expect("add must succeed");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(sp_pr_prst(&shape), "ellipse");

    // Rectangle is prstGeom "rect" too, but must NOT carry the TextBox
    // kind's own cNvSpPr@txBox="1" flag -- checked at the byte level since
    // that attribute isn't part of this crate's own typed Shape subset.
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let part_str = String::from_utf8_lossy(package.part(SLIDE_PART).unwrap().bytes()).into_owned();
    assert!(
        part_str.contains(r#"<p:cNvPr id="4" name="Oval 4"/><p:cNvSpPr/>"#),
        "an Ellipse must have a plain p:cNvSpPr with no txBox flag at all -- got: {part_str}"
    );
}

#[test]
fn add_shape_produces_byte_exact_expected_xml_for_a_minimal_rectangle() {
    let original = tiny_pkg_with_slide();

    let (edited, _new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            kind: NewShapeKind::Rectangle,
            off: (10, 20),
            ext: (30, 40),
            text: None,
            name: Some("MyRect".to_string()),
        },
    )
    .expect("add must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let part_str = String::from_utf8_lossy(package.part(SLIDE_PART).unwrap().bytes()).into_owned();

    let expected = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="MyRect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp>"#;
    assert!(
        part_str.contains(expected),
        "expected the exact synthesized bytes {expected:?} to appear verbatim in the edited \
         part; got: {part_str}"
    );
    // And it must be the part's own new LAST child, immediately before
    // </p:spTree> -- the "appended as the new last top-level child"
    // contract, checked at the byte level.
    assert!(
        part_str.contains(&format!("{expected}</p:spTree>")),
        "the new shape must be the LAST child of p:spTree"
    );
}

#[test]
fn add_shape_escapes_and_round_trips_a_name_containing_xml_special_characters() {
    let original = tiny_pkg_with_slide();
    const TRICKY_NAME: &str = "Tom & Jerry <3 \"quoted\"";

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            name: Some(TRICKY_NAME.to_string()),
            ..minimal_new_shape_spec()
        },
    )
    .expect("add must succeed even with XML-special characters in the name");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(
        shape.name, TRICKY_NAME,
        "the name must decode back to the exact original literal characters -- proves the \
         attribute-value escaping is both applied and correctly reversible"
    );
}

#[test]
fn add_shape_escapes_and_round_trips_text_containing_xml_special_characters() {
    let original = tiny_pkg_with_slide();
    const TRICKY_TEXT: &str = "1 < 2 & 3 > 0, she said \"hi\"";

    let (edited, new_id) = add_shape_and_reserialize(
        &original,
        SLIDE_PART,
        NewShapeSpec {
            text: Some(TRICKY_TEXT.to_string()),
            ..minimal_new_shape_spec()
        },
    )
    .expect("add must succeed even with XML-special characters in the text");

    let shape = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    assert_eq!(
        shape.body.unwrap().paragraphs[0].runs[0].text,
        TRICKY_TEXT,
        "the text must decode back to the exact original literal characters"
    );
}

#[test]
fn add_shape_leaves_every_pre_existing_shape_and_every_other_part_untouched() {
    // tiny_pkg_with_style_slide's own fixture (defined in the
    // combined-style section above) authors TEN real shapes (cNvPr ids
    // 2..=11) -- a thorough isolation check, not just one or two siblings.
    let original = tiny_pkg_with_style_slide();

    let before: Vec<RunProps> = (2u32..=11)
        .map(|id| {
            resolve_run_props_via_engine(
                &original,
                SLIDE_PART,
                ObjectId::derive_shape(SLIDE_PART, id),
                0,
                0,
            )
        })
        .collect();

    let (edited, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");
    assert_eq!(
        new_id,
        ObjectId::derive_shape(SLIDE_PART, 12),
        "fixture's own max existing id is 11"
    );

    for (idx, id) in (2u32..=11).enumerate() {
        let after = resolve_run_props_via_engine(
            &edited,
            SLIDE_PART,
            ObjectId::derive_shape(SLIDE_PART, id),
            0,
            0,
        );
        assert_eq!(
            before[idx], after,
            "shape cNvPr id {id}: must resolve identically before and after an unrelated \
             add_shape_and_reserialize call"
        );
    }

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn add_shape_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_slide();

    let (edited, _new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE1_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE1_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}
