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
    add_shape_and_reserialize, add_title_and_reserialize, delete_paragraph_and_reserialize,
    delete_shape_and_reserialize, duplicate_shape_and_reserialize, group_shapes_and_reserialize,
    insert_paragraph_and_reserialize, reorder_shape_z_order_and_reserialize,
    set_paragraph_alignment_and_reserialize, set_run_color_and_reserialize,
    set_run_style_and_reserialize, set_run_text_and_reserialize, set_shape_fill_and_reserialize,
    set_shape_line_and_reserialize, set_shape_shadow_and_reserialize,
    set_shape_transform_and_reserialize, set_slide_background_and_reserialize,
    ungroup_shapes_and_reserialize, EditError, NewShapeKind, NewShapeSpec, RunStyleEdit,
    ShapeFillEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit, SlideBackgroundEdit,
    ZOrderMove,
};
use xenon_model::index::ModelIndex;
use xenon_model::lift::lift_part;
use xenon_model::loss::detect_losses;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{
    AlignKind, ChildRef, ColorSpec, ColorValue, FillChoiceKind, GroupShape, LiftedPart, ParaProps,
    RunProps, Shape, ShapeNode, UnderlineKind, UnknownBag, Xfrm,
};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
// Separate use block (own cluster, own line) -- avoids editing the existing,
// actively shared import blocks above while several other clusters extend
// this same test file concurrently.
use xenon_model::edit::{set_paragraph_bullet_and_reserialize, ParagraphBulletEdit};
use xenon_model::tree::BulletKind;
// Same posture as the bullet cluster's own separate block immediately
// above: hyperlink cluster's own new imports, own lines.
use xenon_model::edit::set_run_hyperlink_and_reserialize;
use xenon_model::rels::RelMode;
use xenon_model::tree::HlinkClick;
use xenon_opc::container::{read_inventory, read_member_raw_bytes};
// Same posture as the bullet/hyperlink clusters above: this cluster's own
// new import, own line -- the p:graphicFrame duplicate-target tests' own
// [`DeltaKind`] need (the `GraphicFrame` variant itself is reached
// through `ShapeNode::GraphicFrame(..)` pattern matching, never the bare
// type name, so no separate `tree::GraphicFrame` import is needed here).
use xenon_model::loss::DeltaKind;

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
        hlink_click: None,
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
            ..RunStyleEdit::default()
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
            ..RunStyleEdit::default()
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

// ----------------------------------------------------- paragraph-lifecycle path

/// Slide for [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`].
/// Shape `cNvPr id="2"` ("ThreePara") has THREE paragraphs ("First",
/// "Second", "Third") -- enough to exercise insert/delete at the start,
/// middle, and end, and to delete down to one paragraph before
/// [`EditError::CannotDeleteLastParagraph`] must reject the final delete.
/// Shape `id="3"` ("OnePara") has exactly ONE paragraph ("Solo") -- the
/// direct "cannot delete your only paragraph" case, no need to delete
/// twice first. Shape `id="4"` ("Sibling") has ONE paragraph ("Untouched")
/// -- a pure sibling-isolation witness, never itself targeted by any edit
/// in this section's own tests. A root-level `p:clrMapOvr` after
/// `p:cSld` exercises the root `UnknownBag` on the re-emitted part too,
/// the same fixture-design posture [`SLIDE1_XML`] already establishes.
const SLIDE_PARA_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="ThreePara"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>First</a:t></a:r></a:p><a:p><a:r><a:t>Second</a:t></a:r></a:p><a:p><a:r><a:t>Third</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="OnePara"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Solo</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Sibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Untouched</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_para_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_PARA_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, same oracle every other
/// `resolve_*_via_engine` helper in this file already uses) and return the
/// target TOP-LEVEL shape's own freshly-lifted paragraph list, each
/// paragraph reduced to its own first run's text (empty string for a
/// paragraph with no runs at all) -- enough to assert both the exact TEXT
/// and the exact COUNT/ORDER of paragraphs after an insert/delete, the one
/// fact every test in this section cares about.
fn resolve_paragraph_texts_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Vec<String> {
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
        .paragraphs
        .iter()
        .map(|p| p.runs.first().map_or(String::new(), |r| r.text.clone()))
        .collect()
}

/// The group-nested counterpart of [`resolve_paragraph_texts_via_engine`],
/// via [`resolve_shape_node_at_any_depth`] (the same `ModelIndex`-backed
/// any-depth lookup the group-nested run-style/run-text/shape-transform
/// tests above already use).
fn resolve_nested_paragraph_texts_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Vec<String> {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, shape_id);
    let ShapeNode::Shape(shape) = &node else {
        panic!("shape {shape_id:?}: expected ShapeNode::Shape, got a different variant");
    };
    shape
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs
        .iter()
        .map(|p| p.runs.first().map_or(String::new(), |r| r.text.clone()))
        .collect()
}

#[test]
fn insert_paragraph_at_the_start_shifts_existing_paragraphs_down() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0, "Zero".to_string())
            .expect("insert must succeed");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["Zero", "First", "Second", "Third"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_paragraph_in_the_middle_splices_between_existing_siblings() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 2, "Between".to_string())
            .expect("insert must succeed");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second", "Between", "Third"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_paragraph_at_index_equal_to_len_appends_as_the_last_paragraph() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        3,
        "Appended".to_string(),
    )
    .expect("at_index == body.paragraphs.len() must be accepted -- the documented append case");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third", "Appended"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_paragraph_on_a_single_paragraph_shape_at_both_valid_positions() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let before_solo =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0, "Before".to_string())
            .expect("at_index 0 on a one-paragraph shape must succeed");
    assert_eq!(
        resolve_paragraph_texts_via_engine(&before_solo, SLIDE_PART, shape_id),
        vec!["Before", "Solo"]
    );

    let after_solo =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1, "After".to_string())
            .expect("at_index == len() (1) on a one-paragraph shape must succeed");
    assert_eq!(
        resolve_paragraph_texts_via_engine(&after_solo, SLIDE_PART, shape_id),
        vec!["Solo", "After"]
    );
}

#[test]
fn insert_paragraph_rejects_at_index_past_the_end() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 4, "TooFar".to_string());
    assert_eq!(
        result,
        Err(EditError::ParagraphInsertIndexOutOfRange {
            shape_id,
            at_index: 4,
        }),
        "body.paragraphs.len() is 3, so 0..=3 is valid and 4 must be rejected"
    );

    assert_eq!(
        resolve_paragraph_texts_via_engine(&original, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third"],
        "a rejected insert must leave the shape completely unaffected"
    );
}

#[test]
fn insert_paragraph_produces_the_exact_synthesized_bytes_spliced_between_siblings() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        1,
        "Inserted".to_string(),
    )
    .expect("insert must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let part_str = String::from_utf8_lossy(package.part(SLIDE_PART).unwrap().bytes()).into_owned();

    // The fresh paragraph carries an empty `a:rPr` and still no `a:pPr`.
    // The `rPr` is what makes the new run styleable at all -- see
    // `emit::synthesize_new_run_xml`'s own doc comment -- and the absence
    // of `pPr` is still the point this test pins: the insert authors no
    // paragraph properties of its own, so the paragraph inherits.
    let expected_in_context = "<a:p><a:r><a:t>First</a:t></a:r></a:p>\
                               <a:p><a:r><a:rPr/><a:t>Inserted</a:t></a:r></a:p>\
                               <a:p><a:r><a:t>Second</a:t></a:r></a:p>";
    assert!(
        part_str.contains(expected_in_context),
        "expected the exact synthesized bytes -- an empty a:rPr, no a:pPr -- spliced verbatim \
         between First and Second; got: {part_str}"
    );
    assert!(
        !part_str.contains("<a:pPr"),
        "the insert must author no paragraph properties: {part_str}"
    );
}

#[test]
fn insert_paragraph_escapes_and_round_trips_text_containing_xml_special_characters() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    const TRICKY_TEXT: &str = "1 < 2 & 3 > 0, she said \"hi\"";

    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        3,
        TRICKY_TEXT.to_string(),
    )
    .expect("insert must succeed even with XML-special characters in the text");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third", TRICKY_TEXT],
        "the text must decode back to the exact original literal characters"
    );
}

#[test]
fn insert_paragraph_rejects_a_c0_control_character_in_text() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    for bad in ["contains \u{1} here", "contains \u{B} (vertical tab) here"] {
        let result =
            insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1, bad.to_string());
        assert_eq!(
            result,
            Err(EditError::InvalidParagraphText {
                shape_id,
                at_index: 1,
            }),
            "a C0 control character (other than tab/LF/CR) must be a named error, not a panic \
             or a silently written malformed document -- input was {bad:?}"
        );
    }

    assert_eq!(
        resolve_paragraph_texts_via_engine(&original, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third"],
        "a rejected insert must leave the shape completely unaffected"
    );
}

#[test]
fn insert_paragraph_accepts_tab_lf_and_cr_unlike_other_c0_controls() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);
    const TEXT_WITH_LEGAL_CONTROLS: &str = "tab\there\nnewline\rcr";

    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        3,
        TEXT_WITH_LEGAL_CONTROLS.to_string(),
    )
    .expect("tab/LF/CR must be accepted, not rejected as illegal control characters");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third", TEXT_WITH_LEGAL_CONTROLS]
    );
}

#[test]
fn insert_paragraph_empty_string_text_is_a_legal_paragraph_not_an_error() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 3, String::new())
            .expect("an empty string is a legal, deliberately-empty run, not an error");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third", ""]
    );
}

#[test]
fn insert_paragraph_on_a_shape_with_no_txbody_at_all_is_shapehasnotextbody() {
    // tiny_pkg_with_xfrm_slide's own fixture (defined in the shape-transform
    // section above) authors several p:sp elements with p:spPr but NO
    // p:txBody at all -- exactly the case this test needs.
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0, "Text".to_string());
    assert_eq!(result, Err(EditError::ShapeHasNoTextBody { shape_id }));
}

#[test]
fn insert_paragraph_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_para_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, bogus_id, 0, "Text".to_string());
    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus_id }));
}

#[test]
fn insert_paragraph_leaves_sibling_shapes_untouched() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1, "New".to_string())
            .expect("insert must succeed");

    let sibling_one_para = ObjectId::derive_shape(SLIDE_PART, 3);
    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, sibling_one_para),
        vec!["Solo"]
    );
    let sibling_plain = ObjectId::derive_shape(SLIDE_PART, 4);
    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, sibling_plain),
        vec!["Untouched"]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn insert_paragraph_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0, "Zero".to_string())
            .expect("insert must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_PARA_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_PARA_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

/// Deliberately uses [`set_run_text_and_reserialize`], not
/// [`set_run_style_and_reserialize`], as the composability witness: a
/// freshly-synthesized paragraph's own run has NO `a:rPr` at all
/// ([`synthesize_new_paragraph_xml`]'s own doc comment -- exactly
/// `<a:p><a:r><a:t>…</a:t></a:r></a:p>`), and `set_run_style_and_reserialize`
/// requires one to already be present
/// ([`EditError::RunHasNoProperties`]); `set_run_text_and_reserialize` is
/// the primitive explicitly documented to work on a bare run with no
/// `a:rPr` at all, the same reason
/// `add_shape_then_set_run_text_and_reserialize_succeeds_against_the_returned_id`
/// above already composes `add_shape_and_reserialize` with THIS same
/// primitive rather than the style one, for an identical bare new run one
/// level up.
#[test]
fn insert_paragraph_then_set_run_text_and_reserialize_succeeds_against_the_new_paragraph() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let inserted =
        insert_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 3, "Initial".to_string())
            .expect("insert must succeed");

    let retyped = set_run_text_and_reserialize(&inserted, SLIDE_PART, shape_id, 3, 0, "Retyped")
        .expect(
            "set_run_text_and_reserialize must succeed against the freshly-inserted paragraph's \
             own index -- this is the concrete proof it is a real, addressable member of the \
             model, not just bytes that happen to parse",
        );

    assert_eq!(
        resolve_paragraph_texts_via_engine(&retyped, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third", "Retyped"]
    );
}

#[test]
fn insert_paragraph_reaches_a_shape_nested_inside_a_group() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11); // NestedTarget, one p:grpSp deep

    let edited = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        1,
        "NestedNew".to_string(),
    )
    .expect("insert must succeed against a shape nested inside a group");

    assert_eq!(
        resolve_nested_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["NestedTarget", "NestedNew"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_paragraph_removes_the_middle_one_and_shifts_the_rest_up() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1)
        .expect("delete must succeed");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Third"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_paragraph_removes_the_first_one() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0)
        .expect("delete must succeed");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["Second", "Third"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_paragraph_removes_the_last_one() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 2)
        .expect("delete must succeed");

    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, shape_id),
        vec!["First", "Second"]
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_paragraph_produces_the_exact_expected_bytes_making_neighbors_adjacent() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1)
        .expect("delete must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let part_str = String::from_utf8_lossy(package.part(SLIDE_PART).unwrap().bytes()).into_owned();

    assert!(
        !part_str.contains("Second"),
        "the deleted paragraph's own text must not appear anywhere in the re-emitted part"
    );
    assert!(
        part_str.contains(
            "<a:p><a:r><a:t>First</a:t></a:r></a:p><a:p><a:r><a:t>Third</a:t></a:r></a:p>"
        ),
        "First and Third must now be immediately adjacent, byte for byte; got: {part_str}"
    );
}

#[test]
fn delete_paragraph_rejects_out_of_range_index() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 3);
    assert_eq!(
        result,
        Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index: 3,
        })
    );

    assert_eq!(
        resolve_paragraph_texts_via_engine(&original, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third"],
        "a rejected delete must leave the shape completely unaffected"
    );
}

#[test]
fn delete_paragraph_rejects_deleting_the_only_remaining_paragraph() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let result = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0);
    assert_eq!(
        result,
        Err(EditError::CannotDeleteLastParagraph { shape_id })
    );

    assert_eq!(
        resolve_paragraph_texts_via_engine(&original, SLIDE_PART, shape_id),
        vec!["Solo"],
        "a rejected delete must leave the shape completely unaffected"
    );
}

#[test]
fn delete_paragraph_down_to_one_then_rejects_the_final_delete() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let after_one = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1)
        .expect("first delete (of 3) must succeed");
    assert_eq!(
        resolve_paragraph_texts_via_engine(&after_one, SLIDE_PART, shape_id),
        vec!["First", "Third"]
    );

    let after_two = delete_paragraph_and_reserialize(&after_one, SLIDE_PART, shape_id, 0)
        .expect("second delete (of 2) must succeed");
    assert_eq!(
        resolve_paragraph_texts_via_engine(&after_two, SLIDE_PART, shape_id),
        vec!["Third"]
    );

    let result = delete_paragraph_and_reserialize(&after_two, SLIDE_PART, shape_id, 0);
    assert_eq!(
        result,
        Err(EditError::CannotDeleteLastParagraph { shape_id }),
        "the third delete would empty p:txBody down to zero a:p children -- ECMA-376 \
         CT_TextBody requires minOccurs=1, so this must be rejected"
    );
    assert_eq!(
        resolve_paragraph_texts_via_engine(&after_two, SLIDE_PART, shape_id),
        vec!["Third"],
        "the rejected final delete must leave the shape completely unaffected"
    );
}

#[test]
fn delete_paragraph_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_para_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = delete_paragraph_and_reserialize(&original, SLIDE_PART, bogus_id, 0);
    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus_id }));
}

#[test]
fn delete_paragraph_on_a_shape_with_no_txbody_at_all_is_shapehasnotextbody() {
    let original = tiny_pkg_with_xfrm_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0);
    assert_eq!(result, Err(EditError::ShapeHasNoTextBody { shape_id }));
}

#[test]
fn delete_paragraph_leaves_sibling_shapes_untouched() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 1)
        .expect("delete must succeed");

    let sibling_one_para = ObjectId::derive_shape(SLIDE_PART, 3);
    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, sibling_one_para),
        vec!["Solo"]
    );
    let sibling_plain = ObjectId::derive_shape(SLIDE_PART, 4);
    assert_eq!(
        resolve_paragraph_texts_via_engine(&edited, SLIDE_PART, sibling_plain),
        vec!["Untouched"]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_paragraph_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = delete_paragraph_and_reserialize(&original, SLIDE_PART, shape_id, 0)
        .expect("delete must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_PARA_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_PARA_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn delete_paragraph_reaches_a_shape_nested_inside_a_group() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11); // NestedTarget, one p:grpSp deep

    // Set up a 2-paragraph nested shape first (insert_paragraph_and_reserialize's
    // own group reach, already proved separately above), then delete the
    // FIRST of the two -- proving delete's group reach independently
    // without needing a second, dedicated multi-paragraph group fixture.
    let with_second = insert_paragraph_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        1,
        "NestedSecond".to_string(),
    )
    .expect("insert must succeed to set up a 2-paragraph nested shape");

    let deleted = delete_paragraph_and_reserialize(&with_second, SLIDE_PART, shape_id, 0)
        .expect("delete must succeed against a shape nested inside a group");

    assert_eq!(
        resolve_nested_paragraph_texts_via_engine(&deleted, SLIDE_PART, shape_id),
        vec!["NestedSecond"]
    );
}

// ---------------------------------------------------------- z-order edit path

/// A slide proving `reorder_shape_z_order_and_reserialize`'s own reach and
/// scope:
///
/// - Top level: `id="2"` `First`, `id="3"` `Second`, `id="10"` `OuterGroup`
///   (a `p:grpSp`, itself a sibling of `First`/`Second`) -- three
///   top-level children, mixed kind (two `Shape`, one `Group`), enough to
///   exercise all four [`ZOrderMove`] variants plus both boundary no-ops
///   at the top level.
/// - `OuterGroup` (`id="10"`) contains `id="11"` `Inner1`, `id="12"`
///   `Inner2`, and `id="20"` `DeepGroup` (another `p:grpSp`, nested ONE
///   level deep) -- again mixed kind, three children.
/// - `DeepGroup` (`id="20"`) contains `id="21"` `Deep1` and `id="22"`
///   `Deep2` -- two children, nested TWO levels deep, proving the
///   recursive descent genuinely reaches more than one level.
///
/// A brand-new fixture rather than reusing `SLIDE_GROUP_XML` above: this
/// section needs at least 2 children at EVERY level (top, one level deep,
/// two levels deep) to demonstrate a genuine positional swap at each
/// depth, which `SLIDE_GROUP_XML`'s own single-child `InnerGroup` cannot
/// offer -- and `SLIDE_GROUP_XML` is already relied on by many tests
/// above, not a fixture to risk editing for an unrelated section.
const SLIDE_ZORDER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="First"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>First</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Second"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Second</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="OuterGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="11" name="Inner1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Inner1</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="Inner2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Inner2</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="DeepGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="21" name="Deep1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Deep1</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="22" name="Deep2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Deep2</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_zorder_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_ZORDER_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`, the same oracle every `resolve_*`
/// helper above already uses) and return the TOP-LEVEL `p:spTree`
/// children's own ids, in their current array/document order -- the
/// z-order itself (this crate's own render pipeline, confirmed rather
/// than assumed -- see [`ZOrderMove`]'s own doc comment).
fn resolve_top_level_shape_order(pptx_bytes: &[u8], part_name: &str) -> Vec<ObjectId> {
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
    lifted.tree.shapes.iter().map(ShapeNode::id).collect()
}

/// Same oracle as [`resolve_top_level_shape_order`], one level down: the
/// named GROUP's own `children`, in their current array/document order.
/// Panics if `group_id` is not present, at any depth, or does not
/// resolve to a [`ShapeNode::Group`].
fn resolve_group_children_order(
    pptx_bytes: &[u8],
    part_name: &str,
    group_id: ObjectId,
) -> Vec<ObjectId> {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, group_id);
    let ShapeNode::Group(group) = &node else {
        panic!("shape {group_id:?}: expected ShapeNode::Group, got a different variant");
    };
    group.children.iter().map(ShapeNode::id).collect()
}

fn zid(cnvpr_id: u32) -> ObjectId {
    ObjectId::derive_shape(SLIDE_PART, cnvpr_id)
}

#[test]
fn reorder_forward_swaps_with_next_top_level_sibling() {
    let original = tiny_pkg_with_zorder_slide();
    assert_eq!(
        resolve_top_level_shape_order(&original, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)]
    );

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(2), ZOrderMove::Forward)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(3), zid(2), zid(10)],
        "Forward must swap the target with its next LATER sibling only"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_backward_swaps_with_previous_top_level_sibling() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(10), ZOrderMove::Backward)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(10), zid(3)],
        "Backward must swap the target with its next EARLIER sibling only"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_to_front_moves_to_the_very_end_shifting_everyone_else_left() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(2), ZOrderMove::ToFront)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(3), zid(10), zid(2)],
        "ToFront must move the target to the very end, preserving every other \
         sibling's own relative order"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_to_back_moves_to_the_very_start_shifting_everyone_else_right() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(10), ZOrderMove::ToBack)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(10), zid(2), zid(3)],
        "ToBack must move the target to the very start, preserving every other \
         sibling's own relative order"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// Every part's target part bytes, decompressed -- used by the two
/// documented-no-op tests below to assert not merely "order unchanged"
/// but the STRONGER claim "content byte-for-byte identical to the
/// original", since a true no-op reorder re-derives every byte from each
/// child's own untouched original span in its own untouched original
/// position.
fn part_bytes(pptx_bytes: &[u8], part_name: &str) -> Vec<u8> {
    let opc_limits = OpcLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &XmlLimits::default()).expect("bytes must open");
    package
        .part(part_name)
        .expect("part present")
        .bytes()
        .to_vec()
}

#[test]
fn reorder_forward_at_last_position_is_a_documented_noop_not_an_error() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(10), ZOrderMove::Forward)
            .expect("Forward at the last position must succeed, not error");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)],
        "order must be completely unchanged"
    );
    assert_eq!(
        part_bytes(&original, SLIDE_PART),
        part_bytes(&edited, SLIDE_PART),
        "a true no-op reorder must re-derive byte-for-byte identical part content"
    );
}

#[test]
fn reorder_backward_at_first_position_is_a_documented_noop_not_an_error() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(2), ZOrderMove::Backward)
            .expect("Backward at the first position must succeed, not error");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)],
        "order must be completely unchanged"
    );
    assert_eq!(
        part_bytes(&original, SLIDE_PART),
        part_bytes(&edited, SLIDE_PART),
        "a true no-op reorder must re-derive byte-for-byte identical part content"
    );
}

#[test]
fn reorder_one_level_deep_inside_a_group_only_reorders_within_that_group() {
    let original = tiny_pkg_with_zorder_slide();
    assert_eq!(
        resolve_group_children_order(&original, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12), zid(20)]
    );

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(11), ZOrderMove::Forward)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(12), zid(11), zid(20)],
        "the target must move within OuterGroup's own children"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)],
        "OuterGroup's own position among ITS siblings must be completely \
         unaffected by a reorder happening inside it -- the 'never crosses a \
         group boundary' v1 scope boundary"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_two_levels_deep_proves_genuine_recursion_scoped_to_that_one_level() {
    let original = tiny_pkg_with_zorder_slide();
    assert_eq!(
        resolve_group_children_order(&original, SLIDE_PART, zid(20)),
        vec![zid(21), zid(22)]
    );

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(21), ZOrderMove::Forward)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(20)),
        vec![zid(22), zid(21)],
        "the target must move within DeepGroup's own children, two levels deep"
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12), zid(20)],
        "OuterGroup's own children order (one level up from the target) must \
         be completely unaffected"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)],
        "the top level must be completely unaffected"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_to_back_one_level_deep_moves_a_whole_group_among_its_own_siblings() {
    let original = tiny_pkg_with_zorder_slide();

    // id="20" (DeepGroup) is itself a ShapeNode::Group, not a Shape --
    // proves this primitive is generic over EVERY ShapeNode kind, not
    // just Shape/Connector like every mutate-path entry point above it
    // in this module (reorder_shape_z_order_and_reserialize's own doc
    // comment).
    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(20), ZOrderMove::ToBack)
            .expect("reorder must succeed");

    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(20), zid(11), zid(12)],
        "ToBack must move the whole group to the very start of its own siblings"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), zid(10)],
        "the top level must be completely unaffected"
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(20)),
        vec![zid(21), zid(22)],
        "the moved group's own children/content must be completely untouched"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_forward_leaves_every_untouched_shapes_own_bytes_byte_for_byte_identical() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(11), ZOrderMove::Forward)
            .expect("reorder must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let edited_part_str = String::from_utf8_lossy(edited_part_bytes);

    // Direct byte-content proof, not just re-lift equivalence: each
    // untouched sibling's own exact original span (copied verbatim from
    // SLIDE_ZORDER_XML above) must still appear in the edited part --
    // top-level siblings, the same-group sibling not being moved, and an
    // entirely separate nested subtree two levels deep.
    assert!(
        edited_part_str.contains(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="First"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>First</a:t></a:r></a:p></p:txBody></p:sp>"#
        ),
        "top-level sibling id=2 must survive byte-for-byte"
    );
    assert!(
        edited_part_str.contains(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="12" name="Inner2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Inner2</a:t></a:r></a:p></p:txBody></p:sp>"#
        ),
        "same-group sibling id=12 must survive byte-for-byte"
    );
    assert!(
        edited_part_str.contains(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="DeepGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="21" name="Deep1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Deep1</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="22" name="Deep2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Deep2</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp>"#
        ),
        "the entire nested DeepGroup subtree must survive byte-for-byte, unmoved and unmodified"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn reorder_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_zorder_slide();

    let edited =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, zid(2), ZOrderMove::Forward)
            .expect("reorder must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_ZORDER_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_ZORDER_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn reorder_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_zorder_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let err =
        reorder_shape_z_order_and_reserialize(&original, SLIDE_PART, bogus_id, ZOrderMove::Forward)
            .expect_err("an id present nowhere in the shape tree must be a clean error");

    assert_eq!(err, EditError::ShapeNotFound { shape_id: bogus_id });
}

#[test]
fn add_shape_then_reorder_z_order_and_reserialize_succeeds_against_the_returned_id() {
    let original = tiny_pkg_with_zorder_slide();

    let (with_new_shape, new_id) =
        add_shape_and_reserialize(&original, SLIDE_PART, minimal_new_shape_spec())
            .expect("add must succeed");
    // add_shape_and_reserialize's own contract: always appended as the
    // new LAST top-level child.
    assert_eq!(
        resolve_top_level_shape_order(&with_new_shape, SLIDE_PART),
        vec![zid(2), zid(3), zid(10), new_id]
    );

    let edited = reorder_shape_z_order_and_reserialize(
        &with_new_shape,
        SLIDE_PART,
        new_id,
        ZOrderMove::ToBack,
    )
    .expect("reorder against a freshly created shape's own returned id must succeed");

    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![new_id, zid(2), zid(3), zid(10)],
        "the freshly created shape must now be first, every pre-existing \
         shape shifted one step later with its own relative order preserved"
    );
}

// -------------------------------------------- slide-background round trip tests
//
// `xenon_model::edit::set_slide_background_and_reserialize` -- this
// module's first entry point to touch `p:cSld`'s OWN direct children
// (`p:bg`, a SIBLING of `p:spTree`) rather than reaching into `p:spTree`
// itself. Every test above this section is completely unaffected by this
// addition.

/// Slide with an ALREADY-AUTHORED `p:bg/p:bgPr/a:solidFill` (the
/// "replace an existing color" path) plus a `<p:custDataLst/>` AFTER
/// `</p:spTree>` inside `p:cSld` -- exercises this cluster's own
/// ordinal-shift correctness: once `p:bg` joins `p:spTree` as a second
/// typed child at this level, `p:spTree`'s own captured ordinal moves
/// from 0 to 1, so any `p:cSld`-level bag entry anchored after it must
/// shift its own flush point from `AfterTyped(0)` to `AfterTyped(1)` --
/// this fixture is the concrete proof that shift is handled correctly,
/// not merely "the two typed children end up in the right order".
const SLIDE_WITH_BGPR_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp></p:spTree><p:custDataLst/></p:cSld></p:sld>"#;

fn tiny_pkg_with_bgpr_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_WITH_BGPR_XML),
    ])
}

/// Slide with an ALREADY-AUTHORED `p:bg/p:bgRef` (a style-matrix
/// reference, never a direct color) AND an explicit `@showMasterBg="0"`
/// on `p:bg` itself -- exercises both this cluster's "a pre-existing
/// `p:bgRef` is silently replaced by a fresh `p:bgPr`" contract and its
/// "`p:bg`'s own attributes round-trip untouched" contract in one
/// fixture.
const SLIDE_WITH_BGREF_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg showMasterBg="0"><p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_bgref_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_WITH_BGREF_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path and
/// return the named part's bytes as a UTF-8 string -- this section's own
/// substring/byte-exact assertion helper, the same "verify through the
/// engine's own real read path" discipline every other section's own
/// resolver helper follows, just returning raw text instead of one
/// projected typed field (background edits are checked structurally by
/// [`lift_edited`] below AND at the byte level here, since the exact
/// splice position relative to `p:spTree`/other `p:cSld` children is
/// itself part of the contract under test).
fn edited_part_xml(pptx_bytes: &[u8], part_name: &str) -> String {
    let opc_limits = OpcLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &XmlLimits::default())
        .expect("edited bytes must open");
    assert!(
        package.diagnostics().is_empty(),
        "unexpected diagnostics: {:?}",
        package.diagnostics()
    );
    String::from_utf8_lossy(package.part(part_name).expect("part present").bytes()).into_owned()
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `RawTree::parse` + `lift_part`) and return the
/// owned [`LiftedPart`] -- `LiftedPart` carries no borrow of the
/// `RawTree`/`Package` it was produced from (every field is either owned
/// or a plain node-index [`ChildRef`]), so it is safe to return alone.
fn lift_edited(pptx_bytes: &[u8], part_name: &str) -> LiftedPart {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("edited bytes must open");
    assert!(
        package.diagnostics().is_empty(),
        "unexpected diagnostics: {:?}",
        package.diagnostics()
    );
    let part = package.part(part_name).expect("part present");
    let tree = RawTree::parse(part.bytes(), &xml_limits).expect("part parses as XML");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, part_name, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("part must still be shape-bearing");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    lifted
}

/// **Core insert-path proof.** `tiny_pkg_with_slide()`'s own fixture has
/// no `p:bg` at all -- so this exercises [`crate::emit::emit_part_with_bg`]'s
/// own fresh-insert bypass, the trickiest of this cluster's two splice
/// shapes (mirrors [`emit_sp_pr`]'s own fresh-`a:xfrm` case one level
/// down).
#[test]
fn background_insert_fresh_solid_when_absent_is_byte_exact_and_first_child_of_csld() {
    let original = tiny_pkg_with_slide();

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "2595dd".to_string(),
        },
    )
    .expect("must succeed against a slide with no existing p:bg");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    let expected_bg =
        r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="2595DD"/></a:solidFill></p:bgPr></p:bg>"#;
    assert!(
        xml.contains(&format!("<p:cSld>{expected_bg}<p:spTree>")),
        "p:bg must be freshly inserted as p:cSld's own FIRST child, immediately before \
         p:spTree, with the hex normalized to uppercase; got: {xml}"
    );

    let lifted = lift_edited(&edited, SLIDE_PART);
    assert!(
        lifted.bg.is_some(),
        "p:bg must now resolve as a typed child of the re-lifted part"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn background_insert_fresh_none_when_absent_writes_bare_nofill() {
    let original = tiny_pkg_with_slide();

    let edited =
        set_slide_background_and_reserialize(&original, SLIDE_PART, SlideBackgroundEdit::None)
            .expect("must succeed");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    assert!(
        xml.contains("<p:cSld><p:bg><p:bgPr><a:noFill/></p:bgPr></p:bg><p:spTree>"),
        "got: {xml}"
    );
}

#[test]
fn background_replaces_existing_bgpr_solid_fill_and_preserves_trailing_csld_content() {
    let original = tiny_pkg_with_bgpr_slide();

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "112233".to_string(),
        },
    )
    .expect("must succeed against a slide with an existing p:bgPr");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    assert!(
        !xml.contains("AABBCC"),
        "the OLD color must be completely gone, not merely superseded; got: {xml}"
    );
    assert!(
        xml.contains(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></p:bgPr></p:bg><p:spTree>"#
        ),
        "got: {xml}"
    );
    assert!(
        xml.contains("</p:spTree><p:custDataLst/></p:cSld>"),
        "the fixture's own trailing p:custDataLst (anchored AFTER p:spTree) must survive, in \
         its correct position, proving the ordinal shift (p:spTree's own captured ordinal 0 -> \
         1 once p:bg joined the typed set) was accounted for; got: {xml}"
    );

    // The pre-existing shape must resolve completely unaffected.
    let shape =
        resolve_shape_via_engine(&edited, SLIDE_PART, ObjectId::derive_shape(SLIDE_PART, 2));
    assert_eq!(shape.body.unwrap().paragraphs[0].runs[0].text, "Hello");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn background_replaces_existing_bgref_removing_it_entirely_and_preserves_show_master_bg() {
    let original = tiny_pkg_with_bgref_slide();

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "00FF00".to_string(),
        },
    )
    .expect("must succeed against a slide with an existing p:bgRef");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    assert!(
        !xml.contains("bgRef") && !xml.contains("accent1") && !xml.contains("1001"),
        "the old p:bgRef (its own idx, scheme color, and the element itself) must be \
         completely gone, not merely superseded; got: {xml}"
    );
    assert!(
        xml.contains(
            r#"<p:bg showMasterBg="0"><p:bgPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></p:bgPr></p:bg>"#
        ),
        "p:bg's own showMasterBg=\"0\" attribute must round-trip untouched even though its \
         entire CONTENT was replaced; got: {xml}"
    );
}

#[test]
fn background_none_after_bgref_also_removes_it() {
    let original = tiny_pkg_with_bgref_slide();

    let edited =
        set_slide_background_and_reserialize(&original, SLIDE_PART, SlideBackgroundEdit::None)
            .expect("must succeed");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    assert!(!xml.contains("bgRef"), "got: {xml}");
    assert!(
        xml.contains(r#"<p:bg showMasterBg="0"><p:bgPr><a:noFill/></p:bgPr></p:bg>"#),
        "got: {xml}"
    );
}

#[test]
fn background_accepts_lowercase_hex_and_normalizes_to_uppercase_on_output() {
    let original = tiny_pkg_with_slide();

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "ab12ef".to_string(),
        },
    )
    .expect("lowercase hex must be accepted");

    let xml = edited_part_xml(&edited, SLIDE_PART);
    assert!(xml.contains(r#"val="AB12EF""#), "got: {xml}");
    assert!(!xml.contains("ab12ef"), "got: {xml}");
}

#[test]
fn set_slide_background_and_reserialize_rejects_invalid_hex_before_writing_anything() {
    // Deliberately NOT a valid .pptx (not even a ZIP) -- if this ever
    // reached the container-open step, it would fail with a Container/Xml
    // error instead of InvalidBackgroundHex, proving the hex check truly
    // runs before pptx_bytes is opened at all -- the same earliest-
    // possible "reject before writing anything" point this module's own
    // doc comment already establishes as its standing discipline.
    let garbage_bytes: &[u8] = b"not a zip file at all";

    for bad_hex in [
        "#FF0000", "ZZZZZZ", "FFF", "FF00000", "", "12 34 56", "1234567",
    ] {
        let result = set_slide_background_and_reserialize(
            garbage_bytes,
            SLIDE_PART,
            SlideBackgroundEdit::Solid {
                rgb_hex: bad_hex.to_string(),
            },
        );
        assert_eq!(
            result,
            Err(EditError::InvalidBackgroundHex {
                rgb_hex: bad_hex.to_string()
            }),
            "bad_hex = {bad_hex:?}"
        );
    }
}

#[test]
fn set_slide_background_and_reserialize_unknown_part_name_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_slide();

    let result = set_slide_background_and_reserialize(
        &original,
        "/ppt/slides/slide99.xml",
        SlideBackgroundEdit::None,
    );

    assert_eq!(
        result,
        Err(EditError::PartNotFound {
            name: "/ppt/slides/slide99.xml".to_string()
        })
    );
}

#[test]
fn background_two_sequential_edits_compose_solid_then_none_leaving_exactly_one_p_bg() {
    let original = tiny_pkg_with_slide();

    let once = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "654321".to_string(),
        },
    )
    .expect("first edit must succeed");
    let xml_once = edited_part_xml(&once, SLIDE_PART);
    assert!(xml_once.contains("654321"));

    let twice = set_slide_background_and_reserialize(&once, SLIDE_PART, SlideBackgroundEdit::None)
        .expect("second edit, against the FIRST call's own output bytes, must succeed");

    let xml_twice = edited_part_xml(&twice, SLIDE_PART);
    assert!(
        !xml_twice.contains("654321"),
        "the first call's own color must be completely gone; got: {xml_twice}"
    );
    assert!(xml_twice.contains("<a:noFill/>"));
    assert_eq!(
        xml_twice.matches("<p:bg>").count(),
        1,
        "exactly one p:bg must ever be present -- never two stacked from the two sequential \
         calls; got: {xml_twice}"
    );
}

#[test]
fn background_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_slide();

    let edited = set_slide_background_and_reserialize(
        &original,
        SLIDE_PART,
        SlideBackgroundEdit::Solid {
            rgb_hex: "336699".to_string(),
        },
    )
    .expect("must succeed");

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

// ------------------------------------------------------- group/ungroup tests

/// Three top-level shapes with real, non-degenerate `a:xfrm` values (unlike
/// `tiny_pkg_with_slide`'s own two shapes, both bare `<p:spPr/>` with no
/// xfrm at all) -- [`group_shapes_and_reserialize`]'s own tests need real
/// positions to prove the "effective on-screen position resolves
/// unchanged" claim numerically, not merely "the call returned `Ok`".
/// `id="5"` is never a group target in any test below -- it proves an
/// untouched sibling really is untouched.
const GROUP_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="ShapeA"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100000" y="200000"/><a:ext cx="300000" cy="400000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ShapeAText</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="ShapeB"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="500000" y="600000"/><a:ext cx="200000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ShapeBText</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="ShapeC"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="50000" y="50000"/><a:ext cx="100000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ShapeCText</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="UntouchedSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="999000" y="999000"/><a:ext cx="1000" cy="1000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>UntouchedSiblingText</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_group_targets_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", GROUP_SLIDE_XML),
    ])
}

/// A real, unrotated, uniformly-scaled `p:grpSp` (`id="10"`) with two real
/// children (`id="11"`/`id="12"`), each with its own real child-space
/// `a:xfrm` -- [`ungroup_shapes_and_reserialize`]'s own happy-path fixture.
/// `id="2"` is a plain top-level sibling, never inside the group, proving
/// the dissolve leaves it alone.
///
/// Worked numbers (transcribed into the tests below, not re-derived
/// there): group `a:off=(100000,200000)` `a:ext=(400000,300000)`
/// `a:chOff=(0,0)` `a:chExt=(800000,600000)` -> scale exactly `1/2` on
/// BOTH axes (`400000/800000 == 300000/600000`), uniform and positive.
/// ChildA's own child-space `off=(0,0)` `ext=(200000,150000)` -> effective
/// `off=(100000,200000)` `ext=(100000,75000)`. ChildB's own child-space
/// `off=(400000,300000)` `ext=(400000,300000)` -> effective
/// `off=(300000,350000)` `ext=(200000,150000)`. Every one of these divides
/// exactly -- no rounding ambiguity in this fixture's own chosen numbers.
const UNGROUP_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="TopSibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>TopSibling</a:t></a:r></a:p></p:txBody></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="TestGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="100000" y="200000"/><a:ext cx="400000" cy="300000"/><a:chOff x="0" y="0"/><a:chExt cx="800000" cy="600000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="ChildA"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="200000" cy="150000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ChildA</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="ChildB"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="400000" y="300000"/><a:ext cx="400000" cy="300000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>ChildB</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_ungroup_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", UNGROUP_SLIDE_XML),
    ])
}

/// Same shape as [`UNGROUP_SLIDE_XML`]'s own group, but `a:xfrm` carries a
/// non-identity `rot` (15 degrees, `900000` sixtieths-of-a-degree) --
/// [`ungroup_shapes_and_reserialize`]'s own v1 scope boundary test.
const UNGROUP_ROTATED_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="RotatedGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="900000"><a:off x="0" y="0"/><a:ext cx="100000" cy="100000"/><a:chOff x="0" y="0"/><a:chExt cx="100000" cy="100000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="Child"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10000" cy="10000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Child</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_ungroup_rotated_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", UNGROUP_ROTATED_SLIDE_XML),
    ])
}

/// Same shape as [`UNGROUP_SLIDE_XML`]'s own group, but `a:chExt`'s two
/// components are NOT in the same ratio to `a:ext`'s (`cx` scales by
/// `1/2`, `cy` by `2`) -- [`ungroup_shapes_and_reserialize`]'s own v1
/// scope boundary test for a non-uniform child-coordinate remap.
const UNGROUP_NONUNIFORM_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="NonUniformGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="400000" cy="300000"/><a:chOff x="0" y="0"/><a:chExt cx="800000" cy="150000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="Child"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10000" cy="10000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Child</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_ungroup_nonuniform_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", UNGROUP_NONUNIFORM_SLIDE_XML),
    ])
}

/// Same shape as [`UNGROUP_SLIDE_XML`]'s own group, but its one child has a
/// bare `<p:spPr/>` -- no `a:xfrm` at all --
/// [`ungroup_shapes_and_reserialize`]'s own adversarial-input guard test.
const UNGROUP_CHILD_NO_XFRM_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="TestGroup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100000" cy="100000"/><a:chOff x="0" y="0"/><a:chExt cx="100000" cy="100000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="NoXfrmChild"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>NoXfrmChild</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_ungroup_child_no_xfrm_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", UNGROUP_CHILD_NO_XFRM_SLIDE_XML),
    ])
}

/// Resolves `group_id` to an owned [`GroupShape`], at any depth --
/// [`resolve_shape_node_at_any_depth`]'s own already-established ModelIndex
/// oracle, narrowed to the one variant this whole test section needs.
/// Panics if `group_id` is absent or resolves to a different [`ShapeNode`]
/// variant.
fn resolve_group(pptx_bytes: &[u8], part_name: &str, group_id: ObjectId) -> GroupShape {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, group_id);
    let ShapeNode::Group(group) = node else {
        panic!("shape {group_id:?}: expected ShapeNode::Group, got a different variant");
    };
    group
}

/// The renderer's own child-coordinate remap
/// (`xenon_layout::affine::child_remap_transform`'s own `off + (p -
/// chOff) * (ext / chExt)`), reproduced independently here in the TEST (not a
/// call into production code) so this suite's own "position preserved"
/// assertions are a genuine, external check against the SAME formula the
/// engine composes group+child transforms with, not merely "trust the
/// writer's own in-memory state before it was ever serialized". Every
/// value this section's own fixtures use divides exactly (no fractional
/// EMU component), so plain integer arithmetic (no fixed-point/rounding
/// intermediate) is sufficient here -- unlike `xenon_model::edit`'s own
/// internal `round_emu_local`/`axis_scale_fx_local`, which exists so
/// [`ungroup_shapes_and_reserialize`] matches the RENDERER's own
/// fixed-point rounding bit-for-bit even when a ratio is NOT exact, this
/// test-only helper only ever needs to be correct on the exact ratios this
/// section's own fixtures are deliberately built to use.
fn resolve_effective_off(group: &GroupShape, child_off: (i64, i64)) -> (i64, i64) {
    let xfrm = group
        .grp_sp_pr
        .as_ref()
        .expect("group has p:grpSpPr")
        .xfrm
        .as_ref()
        .expect("group has a:xfrm");
    let off = xfrm.off_emu();
    let ext = xfrm.ext_emu();
    let ch_off = xfrm.ch_off.as_ref().map_or((0, 0), |p| (p.x, p.y));
    let ch_ext = xfrm.ch_ext.as_ref().map_or((0, 0), |s| (s.cx, s.cy));
    let ex = off.x + (child_off.0 - ch_off.0) * ext.cx / ch_ext.0;
    let ey = off.y + (child_off.1 - ch_off.1) * ext.cy / ch_ext.1;
    (ex, ey)
}

#[test]
fn group_two_top_level_shapes_succeeds_and_preserves_effective_position() {
    let original = tiny_pkg_with_group_targets_slide();
    let shape_a = zid(2);
    let shape_b = zid(3);

    let (edited, group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[shape_a, shape_b])
            .expect("grouping two real top-level shapes must succeed");

    let group = resolve_group(&edited, SLIDE_PART, group_id);
    assert_eq!(
        group.children.len(),
        2,
        "both targets must be inside the new group, nothing else"
    );

    let node_a = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, shape_a);
    let node_b = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, shape_b);
    let ShapeNode::Shape(a) = &node_a else {
        panic!("shape A must still be a ShapeNode::Shape")
    };
    let ShapeNode::Shape(b) = &node_b else {
        panic!("shape B must still be a ShapeNode::Shape")
    };
    let a_xfrm = a
        .sp_pr
        .as_ref()
        .expect("a has p:spPr")
        .xfrm
        .as_ref()
        .expect("a has a:xfrm");
    let b_xfrm = b
        .sp_pr
        .as_ref()
        .expect("b has p:spPr")
        .xfrm
        .as_ref()
        .expect("b has a:xfrm");

    // group_shapes_and_reserialize's own central claim: it never touches a
    // single child xfrm value -- both must be byte-for-byte the same as
    // the original fixture's own numbers.
    assert_eq!((a_xfrm.off_emu().x, a_xfrm.off_emu().y), (100_000, 200_000));
    assert_eq!(
        (a_xfrm.ext_emu().cx, a_xfrm.ext_emu().cy),
        (300_000, 400_000)
    );
    assert_eq!((b_xfrm.off_emu().x, b_xfrm.off_emu().y), (500_000, 600_000));
    assert_eq!(
        (b_xfrm.ext_emu().cx, b_xfrm.ext_emu().cy),
        (200_000, 100_000)
    );

    // The REQUIRED proof: each child's own EFFECTIVE on-screen position,
    // resolved by composing the group's own freshly-synthesized a:xfrm
    // with that byte-for-byte-unchanged child xfrm, is numerically
    // identical to its own pre-group absolute position.
    assert_eq!(
        resolve_effective_off(&group, (a_xfrm.off_emu().x, a_xfrm.off_emu().y)),
        (100_000, 200_000),
        "shape A's own effective position must be unchanged by grouping"
    );
    assert_eq!(
        resolve_effective_off(&group, (b_xfrm.off_emu().x, b_xfrm.off_emu().y)),
        (500_000, 600_000),
        "shape B's own effective position must be unchanged by grouping"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn group_mints_next_id_and_names_it_powerpoint_style() {
    let original = tiny_pkg_with_group_targets_slide();

    let (edited, group_id) = group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2), zid(3)])
        .expect("group must succeed");

    assert_eq!(
        group_id,
        zid(6),
        "fixture's own max existing id is 5 (shapes 2..=5), so the minted group id must be 6"
    );
    let group = resolve_group(&edited, SLIDE_PART, group_id);
    assert_eq!(group.name, "Group 6");
    assert_eq!(group.cnvpr_id, 6);
}

#[test]
fn group_rejects_fewer_than_two_targets() {
    let original = tiny_pkg_with_group_targets_slide();

    let err = group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2)])
        .expect_err("a single target must be rejected");
    assert_eq!(err, EditError::TooFewGroupTargets { count: 1 });

    let err0 = group_shapes_and_reserialize(&original, SLIDE_PART, &[])
        .expect_err("zero targets must be rejected");
    assert_eq!(err0, EditError::TooFewGroupTargets { count: 0 });
}

#[test]
fn group_rejects_duplicate_target() {
    let original = tiny_pkg_with_group_targets_slide();

    let err = group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2), zid(2)])
        .expect_err("a duplicated id must be rejected");
    assert_eq!(err, EditError::DuplicateGroupTarget { shape_id: zid(2) });
}

#[test]
fn group_rejects_unknown_target() {
    let original = tiny_pkg_with_group_targets_slide();
    let bogus = zid(999);

    let err = group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2), bogus])
        .expect_err("an id with no matching shape must be rejected");
    assert_eq!(err, EditError::GroupTargetNotFound { shape_id: bogus });
}

#[test]
fn group_rejects_an_already_nested_target() {
    let original = tiny_pkg_with_group_slide();
    let top_level = zid(2);
    let nested = zid(11);

    let err = group_shapes_and_reserialize(&original, SLIDE_PART, &[top_level, nested])
        .expect_err("a target already nested inside a p:grpSp must be rejected");
    assert_eq!(err, EditError::GroupTargetNotTopLevel { shape_id: nested });
}

#[test]
fn group_three_shapes_succeeds_and_leaves_the_fourth_sibling_untouched() {
    let original = tiny_pkg_with_group_targets_slide();
    let untouched = zid(5);

    let (edited, group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2), zid(3), zid(4)])
            .expect("grouping three shapes must succeed");

    let group = resolve_group(&edited, SLIDE_PART, group_id);
    assert_eq!(
        group.children.len(),
        3,
        "all three targets, no more, no fewer"
    );

    let sibling = resolve_shape_via_engine(&edited, SLIDE_PART, untouched);
    let sibling_xfrm = sibling
        .sp_pr
        .as_ref()
        .expect("sibling has p:spPr")
        .xfrm
        .as_ref()
        .expect("sibling has a:xfrm");
    assert_eq!(
        (sibling_xfrm.off_emu().x, sibling_xfrm.off_emu().y),
        (999_000, 999_000),
        "the shape never named as a group target must stay top-level, untouched"
    );
}

#[test]
fn group_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_group_targets_slide();

    let (edited, _group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[zid(2), zid(3)])
            .expect("group must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let original_declaration = GROUP_SLIDE_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("GROUP_SLIDE_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte"
    );
}

#[test]
fn ungroup_dissolves_the_group_and_preserves_each_childs_effective_position() {
    let original = tiny_pkg_with_ungroup_slide();
    let group_id = zid(10);
    let child_a = zid(11);
    let child_b = zid(12);

    let edited = ungroup_shapes_and_reserialize(&original, SLIDE_PART, group_id)
        .expect("ungrouping a real, unrotated, uniformly-scaled group must succeed");

    // UNGROUP_SLIDE_XML's own worked example (transcribed in that
    // constant's own doc comment, not re-derived here).
    let a = resolve_shape_via_engine(&edited, SLIDE_PART, child_a);
    let a_xfrm = a
        .sp_pr
        .as_ref()
        .expect("a has p:spPr")
        .xfrm
        .as_ref()
        .expect("a has a:xfrm");
    assert_eq!((a_xfrm.off_emu().x, a_xfrm.off_emu().y), (100_000, 200_000));
    assert_eq!(
        (a_xfrm.ext_emu().cx, a_xfrm.ext_emu().cy),
        (100_000, 75_000)
    );

    let b = resolve_shape_via_engine(&edited, SLIDE_PART, child_b);
    let b_xfrm = b
        .sp_pr
        .as_ref()
        .expect("b has p:spPr")
        .xfrm
        .as_ref()
        .expect("b has a:xfrm");
    assert_eq!((b_xfrm.off_emu().x, b_xfrm.off_emu().y), (300_000, 350_000));
    assert_eq!(
        (b_xfrm.ext_emu().cx, b_xfrm.ext_emu().cy),
        (200_000, 150_000)
    );

    // Both children promoted to TOP LEVEL, at the group's own former
    // position (right after TopSibling), in original relative order; the
    // group id itself no longer resolves anywhere.
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), child_a, child_b]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn ungroup_rejects_an_unknown_group_id() {
    let original = tiny_pkg_with_ungroup_slide();
    let bogus = zid(999);

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, bogus)
        .expect_err("an unknown group id must be rejected");
    assert_eq!(err, EditError::UngroupTargetNotFound { group_id: bogus });
}

#[test]
fn ungroup_rejects_a_plain_shape_id_as_not_a_group() {
    let original = tiny_pkg_with_ungroup_slide();
    let plain_shape = zid(2);

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, plain_shape)
        .expect_err("a plain top-level shape id is not a group");
    assert_eq!(
        err,
        EditError::UngroupTargetNotFound {
            group_id: plain_shape
        }
    );
}

#[test]
fn ungroup_rejects_a_nested_group() {
    let original = tiny_pkg_with_group_slide();
    let nested_group = zid(13); // InnerGroup, nested inside OuterGroup (id=10)

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, nested_group)
        .expect_err("a group nested inside another group must be rejected");
    assert_eq!(
        err,
        EditError::UngroupTargetNotTopLevel {
            group_id: nested_group
        }
    );
}

#[test]
fn ungroup_rejects_a_group_with_no_xfrm_at_all() {
    let original = tiny_pkg_with_group_slide();
    let group_no_xfrm = zid(10); // OuterGroup, self-closing <p:grpSpPr/>

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, group_no_xfrm)
        .expect_err("a group with no a:xfrm to invert must be rejected");
    assert_eq!(
        err,
        EditError::UngroupGroupHasNoXfrm {
            group_id: group_no_xfrm
        }
    );
}

#[test]
fn ungroup_rejects_a_group_whose_own_rotation_is_not_identity() {
    let original = tiny_pkg_with_ungroup_rotated_slide();
    let group_id = zid(10);

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, group_id)
        .expect_err("a rotated group's own xfrm must be rejected in v1");
    assert_eq!(
        err,
        EditError::UngroupUnsupportedGroupTransform { group_id }
    );
}

#[test]
fn ungroup_rejects_a_group_with_nonuniform_child_scale() {
    let original = tiny_pkg_with_ungroup_nonuniform_slide();
    let group_id = zid(10);

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, group_id)
        .expect_err("a group whose ext/chExt ratio differs per axis must be rejected in v1");
    assert_eq!(err, EditError::UngroupUnsupportedChildScale { group_id });
}

#[test]
fn ungroup_rejects_a_child_with_no_xfrm_at_all() {
    let original = tiny_pkg_with_ungroup_child_no_xfrm_slide();
    let group_id = zid(10);
    let child_id = zid(11);

    let err = ungroup_shapes_and_reserialize(&original, SLIDE_PART, group_id)
        .expect_err("a child with no a:xfrm to rewrite must be rejected");
    assert_eq!(err, EditError::UngroupChildHasNoXfrm { group_id, child_id });
}

#[test]
fn ungroup_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_ungroup_slide();

    let edited = ungroup_shapes_and_reserialize(&original, SLIDE_PART, zid(10))
        .expect("ungroup must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let original_declaration = UNGROUP_SLIDE_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("UNGROUP_SLIDE_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte"
    );
}

/// **The strongest proof this pair of primitives can offer**: group two
/// real shapes, then immediately ungroup the group this crate's own
/// [`group_shapes_and_reserialize`] just created, and assert each shape's
/// own final `a:off`/`a:ext` is EXACTLY its ORIGINAL pre-group value --
/// not merely "some plausible position", the literal fixture numbers.
/// [`group_shapes_and_reserialize`]'s own identity-remap construction
/// (`a:chOff == a:off`, `a:chExt == a:ext` exactly) guarantees this round
/// trip is always exact (this module's own doc comment) -- this test is
/// the concrete, executable proof of that claim, not merely the claim
/// itself.
#[test]
fn group_then_ungroup_round_trip_restores_original_effective_positions_exactly() {
    let original = tiny_pkg_with_group_targets_slide();
    let shape_a = zid(2);
    let shape_b = zid(3);

    let (grouped, group_id) =
        group_shapes_and_reserialize(&original, SLIDE_PART, &[shape_a, shape_b])
            .expect("group must succeed");

    let ungrouped = ungroup_shapes_and_reserialize(&grouped, SLIDE_PART, group_id).expect(
        "ungrouping the just-created group must succeed -- it is unrotated with an exactly \
         1:1 child-coordinate remap by construction",
    );

    let a = resolve_shape_via_engine(&ungrouped, SLIDE_PART, shape_a);
    let a_xfrm = a
        .sp_pr
        .as_ref()
        .expect("a has p:spPr")
        .xfrm
        .as_ref()
        .expect("a has a:xfrm");
    assert_eq!(
        (
            a_xfrm.off_emu().x,
            a_xfrm.off_emu().y,
            a_xfrm.ext_emu().cx,
            a_xfrm.ext_emu().cy
        ),
        (100_000, 200_000, 300_000, 400_000),
        "shape A's own off/ext must exactly match its ORIGINAL pre-group values after a full \
         group-then-ungroup round trip"
    );

    let b = resolve_shape_via_engine(&ungrouped, SLIDE_PART, shape_b);
    let b_xfrm = b
        .sp_pr
        .as_ref()
        .expect("b has p:spPr")
        .xfrm
        .as_ref()
        .expect("b has a:xfrm");
    assert_eq!(
        (
            b_xfrm.off_emu().x,
            b_xfrm.off_emu().y,
            b_xfrm.ext_emu().cx,
            b_xfrm.ext_emu().cy
        ),
        (500_000, 600_000, 200_000, 100_000),
        "shape B's own off/ext must exactly match its ORIGINAL pre-group values after a full \
         group-then-ungroup round trip"
    );

    assert_eq!(
        resolve_top_level_shape_order(&ungrouped, SLIDE_PART),
        vec![shape_a, shape_b, zid(4), zid(5)],
        "both shapes restored to top level at the group's own former position, in original \
         relative order, every other sibling still where it was"
    );
}

// ---------------------------------------------- delete/duplicate-shape tests
//
// Both primitives reuse `tiny_pkg_with_group_slide()`'s own `SLIDE_GROUP_XML`
// fixture (defined in the group-nested section above) -- it already
// authors everything this section needs: a top-level shape with an
// authored color (`id=2`, "TopSibling"), a top-level group with two direct
// children plus a nested group two levels deep (`id=10`'s own subtree),
// and a second, entirely separate top-level group (`id=20`). One small
// fixture is added below (`SLIDE_MIXED_KINDS_XML`) specifically to prove
// delete's (and duplicate's, for `p:cxnSp`) reach past `p:sp`/`p:cxnSp`
// into `p:pic` -- no existing fixture in this file authors one.

/// Re-open `pptx_bytes` through the engine's own real read path and
/// confirm `shape_id` no longer resolves ANYWHERE in the part's shape
/// tree, at any `p:grpSp` depth -- the absence counterpart of
/// [`resolve_shape_node_at_any_depth`]'s own presence check, via the same
/// [`ModelIndex`] oracle.
fn assert_shape_absent(pptx_bytes: &[u8], part_name: &str, shape_id: ObjectId) {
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
    assert!(
        index.get(shape_id).is_none(),
        "shape {shape_id:?} must no longer resolve anywhere after deletion"
    );
}

#[test]
fn delete_shape_removes_a_top_level_shape_leaving_every_sibling_untouched() {
    let original = tiny_pkg_with_group_slide();
    let target = zid(2);

    let edited =
        delete_shape_and_reserialize(&original, SLIDE_PART, target).expect("delete must succeed");

    assert_shape_absent(&edited, SLIDE_PART, target);
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(10), zid(20)],
        "the deleted shape's own array slot must be gone; the two groups keep their own \
         relative order"
    );
    let nested_target_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, zid(11));
    let ShapeNode::Shape(nested_target) = &nested_target_node else {
        panic!("expected ShapeNode::Shape for id 11 (NestedTarget)");
    };
    assert_eq!(nested_target.name, "NestedTarget");
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12), zid(13)]
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(20)),
        vec![zid(21)]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_shape_removes_a_shape_one_level_deep_leaving_its_group_sibling_and_the_group_itself() {
    let original = tiny_pkg_with_group_slide();
    let target = zid(12); // NestedSibling, one level inside OuterGroup (id 10).

    let edited =
        delete_shape_and_reserialize(&original, SLIDE_PART, target).expect("delete must succeed");

    assert_shape_absent(&edited, SLIDE_PART, target);
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(13)],
        "NestedSibling's own array slot must be gone; NestedTarget and InnerGroup keep \
         their own relative order"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(10), zid(20)]
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(20)),
        vec![zid(21)]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// **Red-then-green anchor for this whole section** (CLAUDE.md's own
/// standing discipline): with [`emit_group_with_deleted_shape`]'s own
/// `continue` (the line that omits the target instead of pushing it)
/// temporarily commented out by hand during development, this exact test
/// failed with the predicted symptom -- `inner_group.children.is_empty()`
/// false (DeepTarget still present) -- not a compile error, not some
/// unrelated failure. Restoring that one line made this test (and every
/// other test in this section) pass.
#[test]
fn delete_shape_nested_two_levels_deep_proves_genuine_recursion_and_leaves_the_emptied_group_in_place(
) {
    let original = tiny_pkg_with_group_slide();
    let target = zid(14); // DeepTarget, two levels deep inside InnerGroup (id 13).

    let edited =
        delete_shape_and_reserialize(&original, SLIDE_PART, target).expect("delete must succeed");

    assert_shape_absent(&edited, SLIDE_PART, target);

    // v1 scope boundary: InnerGroup (id 13) was DeepTarget's own ONLY
    // child -- it must still resolve, as a Group, now with an EMPTY
    // children list, never itself removed.
    let inner_group_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, zid(13));
    let ShapeNode::Group(inner_group) = &inner_group_node else {
        panic!("expected ShapeNode::Group for id 13 (InnerGroup) even after its only child was deleted");
    };
    assert!(
        inner_group.children.is_empty(),
        "InnerGroup must be left in place with zero children, not removed itself"
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12), zid(13)],
        "OuterGroup's own three children (including InnerGroup's own array slot) are \
         untouched by a delete two levels further down"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_shape_removes_a_whole_group_and_every_descendant_in_one_call() {
    let original = tiny_pkg_with_group_slide();
    let target = zid(13); // InnerGroup itself, containing DeepTarget (id 14).

    let edited =
        delete_shape_and_reserialize(&original, SLIDE_PART, target).expect("delete must succeed");

    assert_shape_absent(&edited, SLIDE_PART, target);
    assert_shape_absent(&edited, SLIDE_PART, zid(14));
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12)],
        "InnerGroup's own array slot must be gone from OuterGroup's own children"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn delete_shape_unknown_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_group_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let err = delete_shape_and_reserialize(&original, SLIDE_PART, bogus_id)
        .expect_err("an id present nowhere in the shape tree must be a clean error");

    assert_eq!(err, EditError::ShapeNotFound { shape_id: bogus_id });
}

#[test]
fn delete_shape_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_group_slide();

    let edited =
        delete_shape_and_reserialize(&original, SLIDE_PART, zid(21)).expect("delete must succeed");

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
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

/// A minimal top-level `p:pic` and `p:cxnSp`, alongside a plain `p:sp` --
/// [`delete_shape_and_reserialize`]'s own claim that every [`ShapeNode`]
/// variant is a valid delete target needs at least one concrete
/// non-`Shape`/`Connector` example to prove, which no other fixture in
/// this file authors (every one of them is built entirely from `p:sp`/
/// `p:grpSp`). The `p:pic`/`p:cxnSp` elements here are each the minimal
/// schema-valid form ECMA requires (`p:nvPicPr`/`p:nvCxnSpPr`, each
/// carrying `p:cNvPr`/`p:cNvPicPr`-or-`p:cNvCxnSpPr`/`p:nvPr`, then
/// `p:blipFill`/`p:spPr` respectively) -- the same minimal `p:pic` shape
/// `crates/xenon-model/tests/lift_p0.rs`'s own fixtures already use,
/// extended here with an equally minimal `p:cxnSp`.
const SLIDE_MIXED_KINDS_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="PlainShape"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>PlainShape</a:t></a:r></a:p></p:txBody></p:sp><p:pic><p:nvPicPr><p:cNvPr id="3" name="Picture1"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId1"/></p:blipFill><p:spPr/></p:pic><p:cxnSp><p:nvCxnSpPr><p:cNvPr id="4" name="Connector1"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr/></p:cxnSp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_mixed_kinds_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_MIXED_KINDS_XML),
    ])
}

#[test]
fn delete_shape_removes_a_p_pic_and_a_p_cxn_sp_each_leaving_the_other_kinds_untouched() {
    let original = tiny_pkg_with_mixed_kinds_slide();
    let plain = zid(2);
    let pic = zid(3);
    let cxn = zid(4);

    let after_pic_deleted = delete_shape_and_reserialize(&original, SLIDE_PART, pic)
        .expect("delete of a p:pic must succeed");
    assert_shape_absent(&after_pic_deleted, SLIDE_PART, pic);
    assert_eq!(
        resolve_top_level_shape_order(&after_pic_deleted, SLIDE_PART),
        vec![plain, cxn],
        "p:sp and p:cxnSp must both still resolve, in their own original relative order"
    );

    let after_cxn_also_deleted = delete_shape_and_reserialize(&after_pic_deleted, SLIDE_PART, cxn)
        .expect("delete of a p:cxnSp must succeed");
    assert_shape_absent(&after_cxn_also_deleted, SLIDE_PART, cxn);
    assert_eq!(
        resolve_top_level_shape_order(&after_cxn_also_deleted, SLIDE_PART),
        vec![plain],
        "the plain p:sp must be the only shape left"
    );
}

#[test]
fn duplicate_shape_inserts_a_fresh_clone_as_the_very_next_top_level_sibling() {
    let original = tiny_pkg_with_group_slide();
    let target = zid(2); // TopSibling -- top-level, a valid v1 target.

    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, target)
        .expect("duplicate must succeed");

    assert_eq!(
        new_id,
        zid(22),
        "the fixture's own existing max cNvPr id is 21 (nested inside SiblingGroup), so the \
         minted id must be strictly greater: 22"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), new_id, zid(10), zid(20)],
        "the clone must land immediately after the original; every other top-level \
         sibling shifts later, its own relative order preserved"
    );

    // Content fidelity: "byte-for-byte structural copy except the id" --
    // the clone must carry the SAME authored color and text as the
    // original.
    let clone = resolve_shape_via_engine(&edited, SLIDE_PART, new_id);
    let original_shape = resolve_shape_via_engine(&edited, SLIDE_PART, target);
    assert_eq!(clone.cnvpr_id, 22);
    assert_eq!(
        clone.name, original_shape.name,
        "p:cNvPr@name is deliberately preserved verbatim, not renamed -- this module's own \
         doc comment states the reasoning"
    );
    assert_eq!(original_shape.name, "TopSibling");
    let clone_body = clone.body.as_ref().expect("clone still has a text body");
    let original_body = original_shape
        .body
        .as_ref()
        .expect("original still has a text body");
    assert_eq!(
        clone_body.paragraphs[0].runs[0].text,
        original_body.paragraphs[0].runs[0].text
    );
    let clone_color = clone_body.paragraphs[0].runs[0]
        .r_pr
        .as_ref()
        .expect("clone's run still has rPr")
        .color
        .as_ref()
        .expect("clone's run still has a color")
        .value
        .clone();
    assert_eq!(clone_color, ColorValue::Srgb("AABBCC".to_string()));

    // Everything nested in either group must resolve completely
    // unaffected -- duplicate never looks inside a p:grpSp at all.
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(10)),
        vec![zid(11), zid(12), zid(13)]
    );
    assert_eq!(
        resolve_group_children_order(&edited, SLIDE_PART, zid(20)),
        vec![zid(21)]
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// **Red-then-green anchor for this whole section** (CLAUDE.md's own
/// standing discipline): with [`emit_sp_tree_with_duplicated_shape`]'s
/// own `items.insert(after + 1, ..)` temporarily changed to
/// `items.insert(0, ..)` during development, this exact test failed with
/// the predicted symptom -- the clone landing FIRST instead of
/// immediately after the original -- not a compile error, not some
/// unrelated failure. Restoring the correct `after + 1` index made this
/// test (and every other test in this section) pass.
#[test]
fn duplicate_shape_mints_strictly_increasing_ids_across_two_sequential_calls() {
    let original = tiny_pkg_with_group_slide();

    let (once_edited, first_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, zid(2))
        .expect("first duplicate must succeed");
    let (twice_edited, second_id) =
        duplicate_shape_and_reserialize(&once_edited, SLIDE_PART, zid(2))
            .expect("second duplicate (against the FIRST call's own output bytes) must succeed");

    assert_ne!(
        first_id, second_id,
        "two sequential duplicates must mint two DIFFERENT ids"
    );
    assert_eq!(first_id, zid(22));
    assert_eq!(
        second_id,
        zid(23),
        "the second call must see the FIRST call's own newly-inserted id 22 and mint \
         strictly past it"
    );
    assert_eq!(
        resolve_top_level_shape_order(&twice_edited, SLIDE_PART),
        vec![zid(2), second_id, first_id, zid(10), zid(20)],
        "both clones target the SAME original (zid(2)) as their own \"insert after\" anchor, \
         so the SECOND clone lands immediately after the original, ahead of the FIRST clone \
         -- not appended after it"
    );
}

#[test]
fn duplicate_shape_rejects_a_shape_nested_inside_a_group_as_a_v1_scope_boundary() {
    let original = tiny_pkg_with_group_slide();

    let err = duplicate_shape_and_reserialize(&original, SLIDE_PART, zid(11))
        .expect_err("a shape nested inside a p:grpSp is out of v1 scope for duplicate");

    assert_eq!(err, EditError::ShapeNotFound { shape_id: zid(11) });
}

#[test]
fn duplicate_shape_rejects_a_group_itself_as_a_v1_scope_boundary() {
    let original = tiny_pkg_with_group_slide();

    let err = duplicate_shape_and_reserialize(&original, SLIDE_PART, zid(10))
        .expect_err("a p:grpSp, even top-level, is never a valid duplicate target in v1");

    assert_eq!(err, EditError::ShapeNotFound { shape_id: zid(10) });
}

#[test]
fn duplicate_shape_unknown_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_group_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let err = duplicate_shape_and_reserialize(&original, SLIDE_PART, bogus_id)
        .expect_err("an id present nowhere in the shape tree must be a clean error");

    assert_eq!(err, EditError::ShapeNotFound { shape_id: bogus_id });
}

#[test]
fn duplicate_shape_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_group_slide();

    let (edited, _new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, zid(2))
        .expect("duplicate must succeed");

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
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn duplicate_shape_works_on_a_top_level_p_cxn_sp_too_not_just_p_sp() {
    let original = tiny_pkg_with_mixed_kinds_slide();
    let cxn = zid(4);

    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, cxn)
        .expect("duplicate of a top-level p:cxnSp must succeed");

    assert_eq!(
        new_id,
        zid(5),
        "the fixture's own existing max cNvPr id is 4"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), zid(3), cxn, new_id],
        "the cloned connector must land immediately after the original connector"
    );
}

/// [`SLIDE_MIXED_KINDS_XML`]'s own `p:pic` (`cNvPr id="3"`,
/// `a:blip@r:embed="rId1"`) paired with a REAL, resolvable `.rels` file
/// this time -- `rId1` resolving to a real `ppt/media/image1.png` member
/// via a genuine `.../relationships/image` relationship. Exercises
/// [`duplicate_shape_and_reserialize`]'s own `p:pic` "mint a fresh
/// relationship row, cloning the original's own Type/Target" path for
/// real -- [`tiny_pkg_with_mixed_kinds_slide`]'s own package has no
/// `.rels` file at all, so `rId1` there is a deliberately dangling
/// reference (the OTHER branch, exercised by
/// `duplicate_shape_of_a_p_pic_with_no_rels_file_leaves_the_dangling_embed_id_untouched`
/// below).
const SLIDE_PIC_RELS_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;

const SLIDE_PIC_RELS_PART: &str = "/ppt/slides/_rels/slide1.xml.rels";

/// Adds a `png` `Default` entry to [`CT_XML`]'s own base set -- the real
/// `ppt/media/image1.png` member [`tiny_pkg_with_pic_rels_slide`] adds
/// needs a real content type, the same reason [`CT_XML_WITH_SLIDE_LAYOUT`]'s
/// own `Override` exists for ITS added part, one cluster up.
const CT_XML_WITH_MEDIA: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
</Types>"#;

fn tiny_pkg_with_pic_rels_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML_WITH_MEDIA),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_MIXED_KINDS_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_PIC_RELS_XML),
        (
            "ppt/media/image1.png",
            b"\x89PNG\r\n\x1a\nnot a real png -- contents are never inspected by this primitive",
        ),
    ])
}

#[test]
fn duplicate_shape_works_on_a_top_level_p_pic_too_mints_a_fresh_relationship_and_clones_the_row() {
    let original = tiny_pkg_with_pic_rels_slide();
    let pic = zid(3); // "Picture1", a:blip@r:embed="rId1"

    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, pic)
        .expect("duplicate of a top-level p:pic with a resolvable a:blip@r:embed must succeed");

    assert_eq!(
        new_id,
        zid(5),
        "the fixture's own existing max cNvPr id is 4 (the p:cxnSp, id=4)"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), pic, new_id, zid(4)],
        "the cloned picture must land immediately after the original picture, ahead of the \
         untouched p:cxnSp"
    );

    let clone_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, new_id);
    let ShapeNode::Picture(clone) = &clone_node else {
        panic!("expected ShapeNode::Picture for the freshly-duplicated shape");
    };
    assert_eq!(clone.cnvpr_id, 5);
    assert_eq!(
        clone.name, "Picture1",
        "p:cNvPr@name is preserved verbatim, unlike @id -- same posture as the p:sp/p:cxnSp path"
    );
    assert_eq!(
        clone.image_rel.as_deref(),
        Some("rId2"),
        "a FRESH relationship id must be minted (rId1 already taken by the original)"
    );

    let original_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, pic);
    let ShapeNode::Picture(original_pic) = &original_node else {
        panic!("expected ShapeNode::Picture for the original shape");
    };
    assert_eq!(
        original_pic.image_rel.as_deref(),
        Some("rId1"),
        "the ORIGINAL picture's own relationship id must be untouched by the clone's own mint"
    );

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let graph = package.rel_graph();
    let original_edge = graph
        .edge(SLIDE_PART, "rId1")
        .expect("rId1 must still resolve");
    let cloned_edge = graph
        .edge(SLIDE_PART, "rId2")
        .expect("the freshly-minted rId2 must resolve");
    assert_eq!(cloned_edge.mode, RelMode::Internal);
    assert_eq!(
        cloned_edge.type_uri, original_edge.type_uri,
        "the cloned relationship must carry the SAME Type as the original"
    );
    assert_eq!(
        cloned_edge.target_raw, original_edge.target_raw,
        "the cloned relationship must point at the SAME Target as the original -- a fresh id \
         pointing at shared media, never a new media file and never the original id shared \
         between two shapes"
    );
    assert_ne!(
        cloned_edge.id, original_edge.id,
        "two independent relationship rows, never the same id shared between the two now- \
         independent pictures"
    );

    assert_only_named_parts_changed(&original, &edited, &[SLIDE_PART, SLIDE_PIC_RELS_PART]);
}

#[test]
fn duplicate_shape_of_a_p_pic_with_no_rels_file_leaves_the_dangling_embed_id_untouched() {
    // tiny_pkg_with_mixed_kinds_slide's own package has NO
    // ppt/slides/_rels/slide1.xml.rels at all -- rId1 is a pre-existing,
    // dangling reference this primitive did not create and must not
    // fabricate a relationship row for.
    let original = tiny_pkg_with_mixed_kinds_slide();
    let pic = zid(3);

    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, pic)
        .expect("duplicate of a p:pic with a dangling a:blip@r:embed must still succeed");

    let clone_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, new_id);
    let ShapeNode::Picture(clone) = &clone_node else {
        panic!("expected ShapeNode::Picture for the freshly-duplicated shape");
    };
    assert_eq!(
        clone.image_rel.as_deref(),
        Some("rId1"),
        "with no .rels file to clone a real row from, the clone keeps the SAME (already- \
         dangling) id -- nothing real to mint from, so nothing is fabricated"
    );

    // No second part was ever touched -- no .rels file existed before and
    // none was created.
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

/// A plain top-level `p:sp` (`id="2"`) plus a top-level `p:graphicFrame`
/// (`id="3"`, `Chart1`) wrapping a minimal, non-table `a:graphicData` (a
/// chart-shaped `uri`, no `a:tbl` -- this section never exercises table
/// mining, only the clone-as-sibling mechanism itself, so the graphic's
/// own internals are the minimal schema-shaped form
/// `crates/xenon-model/tests/lift_p0.rs`'s own "graphicFrame non-table
/// graphicData" fixture already establishes for the identical reason: a
/// real `a:graphic/a:graphicData@uri` this crate's `mine_graphic_uri`
/// resolves without a diagnostic). A brand-new fixture, not
/// `SLIDE_MIXED_KINDS_XML`/`SLIDE_GROUP_XML` above -- both are already
/// relied on by many tests, not fixtures to risk editing for an unrelated
/// kind. The `p:graphicFrame` is deliberately the LAST top-level shape
/// (a trailing same-tag position, the one splice position this module's
/// own `assert_loss_detection_...` test below leans on -- see that
/// test's own doc comment for why).
const SLIDE_GRAPHIC_FRAME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="PlainShape"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>PlainShape</a:t></a:r></a:p></p:txBody></p:sp><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="3" name="Chart1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_graphic_frame_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_GRAPHIC_FRAME_XML),
    ])
}

#[test]
fn duplicate_shape_works_on_a_top_level_p_graphic_frame_too_no_relationship_ever_minted() {
    let original = tiny_pkg_with_graphic_frame_slide();
    let frame = zid(3); // "Chart1"

    let (edited, new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, frame)
        .expect("duplicate of a top-level p:graphicFrame must succeed");

    assert_eq!(
        new_id,
        zid(4),
        "the fixture's own existing max cNvPr id is 3 (the p:graphicFrame itself)"
    );
    assert_eq!(
        resolve_top_level_shape_order(&edited, SLIDE_PART),
        vec![zid(2), frame, new_id],
        "the cloned graphic frame must land immediately after the original, as the new LAST \
         top-level shape"
    );

    let clone_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, new_id);
    let ShapeNode::GraphicFrame(clone) = &clone_node else {
        panic!("expected ShapeNode::GraphicFrame for the freshly-duplicated shape, got {clone_node:?}");
    };
    assert_eq!(clone.cnvpr_id, 4);
    assert_eq!(
        clone.name, "Chart1",
        "p:cNvPr@name is preserved verbatim, unlike @id -- same posture as every other kind \
         this primitive clones"
    );
    let clone_xfrm = clone.xfrm.as_ref().expect("clone still has p:xfrm");
    assert_eq!(clone_xfrm.off_emu().x, 100);
    assert_eq!(clone_xfrm.off_emu().y, 200);
    assert_eq!(clone_xfrm.ext_emu().cx, 300);
    assert_eq!(clone_xfrm.ext_emu().cy, 400);
    assert_eq!(
        clone.graphic_ref.as_ref().map(|g| g.uri.as_str()),
        Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
        "the graphic's own a:graphicData@uri must survive the clone verbatim"
    );

    let original_node = resolve_shape_node_at_any_depth(&edited, SLIDE_PART, frame);
    let ShapeNode::GraphicFrame(original_frame) = &original_node else {
        panic!("expected ShapeNode::GraphicFrame for the original shape");
    };
    assert_eq!(
        original_frame.cnvpr_id, 3,
        "the ORIGINAL frame's own id must be untouched by the clone's own mint"
    );

    // The defining difference from the p:pic path: a p:graphicFrame never
    // mints a relationship, whatever its own internals reference (this
    // function's own doc comment, "Relationship handling") -- so only
    // SLIDE_PART itself changes, no .rels file is created or touched.
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);

    // Direct byte-content proof of the "clone and original SHARE the
    // untouched r:id" consequence that same doc comment states plainly --
    // the c:chart's own r:id="rId1" must appear exactly TWICE post-clone
    // (once per graphicFrame), never rewritten to a fresh id on either
    // side.
    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();
    let text = String::from_utf8_lossy(edited_part_bytes);
    assert_eq!(
        text.matches(r#"r:id="rId1""#).count(),
        2,
        "both the original and the clone must still carry the SAME, untouched r:id=\"rId1\" -- \
         got: {text}"
    );
}

/// **Loss-detection coverage for the new `p:graphicFrame` arm.**
/// `duplicate_shape_and_reserialize` is one of the primitives this
/// crate's own `xenon_model::loss` module doc comment explicitly leaves
/// UN-contracted (no dedicated `EditOpKind` -- its clone content is an
/// unbounded copy of whatever the original happens to carry, not a small
/// fixed shape any contract could enumerate; see that module's own doc
/// comment, "The remaining primitives this module still does not
/// contract"). So a duplicated `p:graphicFrame` "fits the existing
/// duplicate coverage" rather than needing its own `EditOpKind`, exactly
/// like the pre-existing `p:sp`/`p:cxnSp`/`p:pic` targets -- this test
/// proves `detect_losses` still correctly CHARACTERIZES the change even
/// though nothing claims to explain it away: with `applied_ops: &[]`,
/// every delta inside `SLIDE_PART` lands in `unexplained`.
///
/// **What "correctly explains" means for an un-contracted primitive**:
/// not one collapsed row -- `detect_losses` recurses INTO a freshly
/// inserted subtree exactly the way
/// `shape_inserted_trailing_is_explained`'s own `explained` rows already
/// prove it does for `add_shape_and_reserialize`'s fresh `p:sp` (one
/// `ElementInserted` row for the element itself, PLUS one more for every
/// descendant element/attribute inside it) -- confirmed here directly:
/// this clone's own `p:cNvPr@id`/`@name`, `p:xfrm`/`a:off`/`a:ext`, and
/// `a:graphic/a:graphicData@uri`/`c:chart@r:id` each surface as their own
/// row. The real soundness property this test proves is narrower and
/// more important than a row COUNT: every single row is scoped inside the
/// fresh clone's own subtree (anchored `p:graphicFrame#1`, the SECOND
/// `p:graphicFrame` in document order) or is the clone's own top-level
/// insertion itself -- NOTHING targets the untouched `p:sp` sibling or
/// the untouched ORIGINAL `p:graphicFrame` (`p:graphicFrame#0`). That
/// clean localization depends on `SLIDE_GRAPHIC_FRAME_XML`'s own
/// deliberately TRAILING `p:graphicFrame` position (this crate's own
/// documented same-tag-ambiguity limitation, `xenon_model::loss`'s own
/// module doc comment: only a trailing same-tag splice is immune to
/// `align_children` mis-pairing an unrelated sibling against the fresh
/// clone).
#[test]
fn duplicate_shape_of_a_p_graphic_frame_is_explained_as_one_clean_insertion() {
    let original = tiny_pkg_with_graphic_frame_slide();
    let frame = zid(3);

    let (edited, _new_id) = duplicate_shape_and_reserialize(&original, SLIDE_PART, frame)
        .expect("duplicate of a top-level p:graphicFrame must succeed");

    let summary = detect_losses(&original, &edited, SLIDE_PART, None, &[])
        .expect("detect_losses must not error on these well-formed fixtures");

    assert!(
        summary.explained.is_empty(),
        "duplicate_shape_and_reserialize is deliberately un-contracted -- with applied_ops: \
         &[], nothing should ever land in `explained`: {:?}",
        summary.explained
    );
    assert!(
        !summary.unexplained.is_empty(),
        "the clone's own insertion must be DETECTED, not silently missed"
    );

    const SP_TREE_PATH: &str = "p:sld#0/p:cSld#0/p:spTree#0";
    const CLONE_SUBTREE_PREFIX: &str = "p:sld#0/p:cSld#0/p:spTree#0/p:graphicFrame#1";

    for row in &summary.unexplained {
        assert_eq!(
            row.part, SLIDE_PART,
            "every delta must concern the one part actually touched: {row:?}"
        );
        assert!(
            row.path == SP_TREE_PATH || row.path.starts_with(CLONE_SUBTREE_PREFIX),
            "every delta must be either the clone's own top-level insertion at p:spTree, or \
             scoped strictly inside the clone's own subtree (p:graphicFrame#1) -- never against \
             the untouched p:sp sibling or the untouched ORIGINAL p:graphicFrame \
             (p:graphicFrame#0): {row:?}"
        );
    }

    let top_level_inserts: Vec<_> = summary
        .unexplained
        .iter()
        .filter(|r| r.path == SP_TREE_PATH)
        .collect();
    assert_eq!(
        top_level_inserts.len(),
        1,
        "expected exactly one row anchored at p:spTree itself (the clone's own top-level \
         insertion), not the untouched original re-flagged too: {:?}",
        summary.unexplained
    );
    assert!(
        matches!(
            &top_level_inserts[0].kind,
            DeltaKind::ElementInserted { tag } if tag == "p:graphicFrame"
        ),
        "the one p:spTree-anchored row must be the inserted p:graphicFrame itself: {:?}",
        top_level_inserts[0]
    );
}

// ------------------------------------------ shape-fill/shape-line round trip

/// A slide with several shapes, each set up to exercise one distinct
/// shape-fill/shape-line scenario: `id="2"` `a:xfrm`+`a:prstGeom` only, no
/// fill, no `a:ln` (the "fresh-insert fill, nothing else present" case);
/// `id="3"` adds an already-authored `a:solidFill` (`0000FF`) (the
/// "replace an existing solid fill" case); `id="4"` an already-authored
/// `a:noFill` (the "replace noFill with solidFill" case); `id="5"` an
/// already-authored `a:gradFill` (the "existing fill this primitive does
/// not recognize" reject case); `id="6"` `a:xfrm`+`a:prstGeom`+an already-
/// authored `a:ln w="12700"` with NO fill on `p:spPr` and NO fill inside
/// the `a:ln` (the "fresh-insert fill must land BEFORE an already-existing
/// a:ln" placement-order proof); `id="7"` `a:xfrm`+`a:prstGeom`+an
/// already-authored `a:solidFill` (`00FF00`), no `a:ln` (the "fresh-insert
/// a:ln must land AFTER an already-existing fill" placement-order proof);
/// `id="8"` an already-authored `a:ln w="9525"` wrapping `a:solidFill`
/// (`FF0000`) (independent width/color touch-tracking); `id="9"` an
/// already-authored `a:ln` with NO `@w` wrapping `a:noFill` (the
/// "replace noFill with solidFill inside an existing a:ln" case, and the
/// "add @w to an existing a:ln that never had one, fill child untouched"
/// case); `id="10"` an already-authored `a:ln w="1000"` wrapping
/// `a:gradFill` (the "existing a:ln fill this primitive does not
/// recognize" reject case -- but only when a color edit is actually
/// requested); `id="11"` a `p:sp` with no `p:spPr` at all (the
/// `EditError::ShapeHasNoSpPr` path, same adversarial-but-real fixture
/// shape [`SLIDE_XFRM_XML`]'s own `id="7"` already establishes one
/// cluster over); `id="12"` an untouched sibling with its own real
/// fill/line, used only to prove isolation; `id="13"` a totally empty
/// self-closing `<p:spPr/>` (no `a:xfrm`, no `a:prstGeom`, nothing) --
/// the "fresh-insert fill/line with absolutely nothing else present"
/// baseline case.
const SLIDE_FILL_LINE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="NoFillNoLn"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="ExistingSolidFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="ExistingNoFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="ExistingGradFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst></a:gradFill></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="FillBeforeExistingLn"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="12700"/></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="LnAfterExistingFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="ExistingLnWidthAndFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="9525"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="ExistingLnNoFillNoWidth"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln><a:noFill/></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="10" name="ExistingLnGradFill"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="1000"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst></a:gradFill></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="11" name="NoSpPrAtAll"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="12" name="Sibling"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill><a:ln w="555"><a:solidFill><a:srgbClr val="123456"/></a:solidFill></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="13" name="BareSpPr"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_fill_line_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_FILL_LINE_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path (same
/// oracle [`resolve_shape_xfrm_via_engine`] already uses), asserting a
/// clean lift (no diagnostics -- these fixtures are always well-formed),
/// and return the target part's own complete text. `set_shape_fill_and_reserialize`/
/// `set_shape_line_and_reserialize` deliberately never lift the fill
/// choice/`a:ln` as permanent, mutable [`crate::tree::SpPr`] fields at all
/// (see [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc comment for the
/// real-file-render regression that established design), so unlike
/// [`resolve_shape_xfrm_via_engine`]'s own typed return, there is no
/// [`crate::tree::SpPr::fill`]/`::ln` to hand back — every test in this
/// section verifies the writer's own output through the part's real,
/// re-parsed text instead ([`shape_span`] narrows it to one shape's own
/// span when a test needs that).
fn part_text_via_engine(pptx_bytes: &[u8], part_name: &str) -> String {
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
    lift_part(&tree, part_name, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("part must still be shape-bearing after the edit");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    String::from_utf8(part.bytes().to_vec()).expect("valid utf8")
}

/// Narrow `part_text` (as [`part_text_via_engine`] returns it) down to
/// exactly one `<p:sp>...</p:sp>` span, identified by its own
/// `p:cNvPr@name` -- [`SLIDE_FILL_LINE_XML`]'s own fixture shapes never
/// nest (no `p:grpSp` in this fixture), so "the nearest preceding
/// `<p:sp>` through the next `</p:sp>`" around the name marker is exact.
fn shape_span<'a>(part_text: &'a str, cnvpr_name: &str) -> &'a str {
    let name_marker = format!(r#"name="{cnvpr_name}""#);
    let name_pos = part_text
        .find(&name_marker)
        .unwrap_or_else(|| panic!("shape named {cnvpr_name:?} not found in: {part_text}"));
    let start = part_text[..name_pos]
        .rfind("<p:sp>")
        .expect("enclosing <p:sp> start tag");
    let end = part_text[name_pos..]
        .find("</p:sp>")
        .map(|rel| name_pos + rel + "</p:sp>".len())
        .expect("closing </p:sp>");
    &part_text[start..end]
}

#[test]
fn round_trip_shape_fill_inserts_a_fresh_solid_fill_when_absent() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "112233".to_string(),
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "NoFillNoLn");
    assert!(
        span.contains(r#"<a:solidFill><a:srgbClr val="112233"/></a:solidFill>"#),
        "fill must now be present: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_fill_fresh_insert_lands_before_an_already_existing_a_ln() {
    // id="6": a:xfrm + a:prstGeom + an already-existing a:ln, no fill at
    // all -- proves emit_sp_pr_fill's own fresh-insert path places the
    // new a:solidFill BEFORE the pre-existing a:ln, not after it (the
    // exact placement risk that function's own doc comment documents).
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "AABBCC".to_string(),
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let bytes = package
        .part(SLIDE_PART)
        .expect("part present")
        .bytes()
        .to_vec();
    let text = String::from_utf8(bytes).expect("valid utf8");
    let fill_pos = text
        .find("AABBCC")
        .expect("the new fill's own hex value must appear in the output");
    let ln_pos = text
        .find(r#"<a:ln w="12700""#)
        .expect("the pre-existing a:ln must still be present, byte-for-byte");
    assert!(
        fill_pos < ln_pos,
        "the freshly-inserted a:solidFill must be spliced BEFORE the pre-existing a:ln, not \
         after -- fill at {fill_pos}, ln at {ln_pos} in: {text}"
    );

    let span = shape_span(&text, "FillBeforeExistingLn");
    assert!(
        span.contains("solidFill"),
        "fill must now be present: {span}"
    );
    assert!(
        span.contains(r#"<a:ln w="12700""#),
        "the pre-existing a:ln must survive the fill edit: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_fill_replaces_an_already_authored_solid_fill() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "ff00ff".to_string(),
        },
    )
    .expect("edit must succeed -- lowercase hex is accepted and normalized");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let bytes = package
        .part(SLIDE_PART)
        .expect("part present")
        .bytes()
        .to_vec();
    let text = String::from_utf8(bytes).expect("valid utf8");
    assert!(
        text.contains("FF00FF"),
        "input hex must be normalized to uppercase in the output: {text}"
    );
    assert!(
        !text.contains("0000FF"),
        "the old color must not survive: {text}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_fill_replaces_an_already_authored_no_fill_with_solid() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "00FF00".to_string(),
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingNoFill");
    assert!(
        span.contains(r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#),
        "the a:noFill must now be a solid fill: {span}"
    );
    assert!(
        !span.contains("noFill"),
        "the old a:noFill must not survive: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_fill_writes_an_explicit_no_fill() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited =
        set_shape_fill_and_reserialize(&original, SLIDE_PART, shape_id, ShapeFillEdit::None)
            .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingSolidFill");
    assert!(
        span.contains("<a:noFill/>"),
        "fill must now be explicit noFill: {span}"
    );
    assert!(
        !span.contains("0000FF"),
        "the old color must not survive: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_shape_fill_and_reserialize_rejects_an_unrecognized_existing_fill() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let result = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "000000".to_string(),
        },
    );
    assert_eq!(
        result,
        Err(EditError::UnsupportedExistingFill {
            shape_id,
            kind: FillChoiceKind::Gradient,
        }),
        "an existing a:gradFill must be rejected, never silently overwritten"
    );
}

#[test]
fn set_shape_fill_and_reserialize_rejects_an_invalid_hex_before_writing_anything() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "not-a-color".to_string(),
        },
    );
    assert_eq!(
        result,
        Err(EditError::InvalidFillColor {
            shape_id,
            rgb_hex: "not-a-color".to_string(),
        })
    );
}

#[test]
fn set_shape_fill_and_reserialize_rejects_a_shape_with_no_sppr_at_all() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let result = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "ABABAB".to_string(),
        },
    );
    assert_eq!(result, Err(EditError::ShapeHasNoSpPr { shape_id }));
}

#[test]
fn set_shape_fill_and_reserialize_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_fill_line_slide();
    let bogus = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        bogus,
        ShapeFillEdit::Solid {
            rgb_hex: "ABABAB".to_string(),
        },
    );
    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus }));
}

#[test]
fn round_trip_shape_fill_leaves_sibling_shape_on_the_same_part_untouched() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "998877".to_string(),
        },
    )
    .expect("edit must succeed");

    // An untouched sibling's own span must be byte-for-byte identical --
    // this crate's own "every sibling not on the edit path is wrapped
    // verbatim" contract ([`crate::emit`]'s own module doc comment), the
    // strongest possible check (a byte-identical span implies every
    // resolved field is also identical, without needing per-field
    // comparisons).
    let before_text = part_text_via_engine(&original, SLIDE_PART);
    let after_text = part_text_via_engine(&edited, SLIDE_PART);
    assert_eq!(
        shape_span(&before_text, "Sibling"),
        shape_span(&after_text, "Sibling"),
        "an untouched sibling's own p:spPr must be byte-for-byte identical"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// --------------------------------------------------------- shape-line tests

#[test]
fn round_trip_shape_line_inserts_a_fresh_a_ln_with_width_and_color() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("FF8800".to_string()),
            width_emu: Some(38100),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "NoFillNoLn");
    assert!(
        span.contains(
            r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="FF8800"/></a:solidFill></a:ln>"#
        ),
        "a:ln with the new width and color must now be present: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_line_fresh_insert_width_only_omits_at_w_default_no_color_child() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(50800),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "NoFillNoLn");
    assert!(
        span.contains(r#"<a:ln w="50800"/>"#),
        "a:ln must carry only the new width, self-closing, no color child at all: {span}"
    );
}

#[test]
fn round_trip_shape_line_fresh_insert_lands_after_an_already_existing_fill() {
    // id="7": a:xfrm + a:prstGeom + an already-existing a:solidFill, no
    // a:ln at all -- proves emit_sp_pr_ln's own fresh-insert path places
    // the new a:ln AFTER the pre-existing fill, not before it.
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("445566".to_string()),
            width_emu: Some(19050),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let bytes = package
        .part(SLIDE_PART)
        .expect("part present")
        .bytes()
        .to_vec();
    let text = String::from_utf8(bytes).expect("valid utf8");
    let fill_pos = text
        .find("00FF00")
        .expect("the pre-existing fill's own hex value must still be present, byte-for-byte");
    let ln_pos = text
        .find(r#"<a:ln w="19050""#)
        .expect("the freshly-inserted a:ln must appear");
    assert!(
        fill_pos < ln_pos,
        "the pre-existing a:solidFill must stay BEFORE the freshly-inserted a:ln, not after -- \
         fill at {fill_pos}, ln at {ln_pos} in: {text}"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_line_width_only_edit_leaves_existing_color_byte_identical() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 8);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(25400),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingLnWidthAndFill");
    assert!(
        span.contains(r#"<a:ln w="25400">"#),
        "the width must be updated: {span}"
    );
    assert!(
        span.contains(r#"<a:srgbClr val="FF0000"/>"#),
        "the untouched color's own original bytes must survive verbatim: {span}"
    );
}

#[test]
fn round_trip_shape_line_color_only_edit_leaves_existing_width_byte_identical() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 8);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("00AAFF".to_string()),
            width_emu: None,
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingLnWidthAndFill");
    assert!(
        span.contains(r#"<a:ln w="9525">"#),
        "the untouched width must survive exactly: {span}"
    );
    assert!(
        span.contains("00AAFF"),
        "the new color must be present: {span}"
    );
    assert!(
        !span.contains("FF0000"),
        "the old color must not survive: {span}"
    );
}

#[test]
fn round_trip_shape_line_replaces_no_fill_with_solid_and_adds_width_on_an_a_ln_with_no_w() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("112233".to_string()),
            width_emu: Some(6350),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingLnNoFillNoWidth");
    assert!(
        span.contains(
            r#"<a:ln w="6350"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln>"#
        ),
        "a:ln must now have both the new width and the new solid color, noFill replaced: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_shape_line_and_reserialize_rejects_an_unrecognized_existing_line_fill_when_setting_color() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 10);

    let result = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("000000".to_string()),
            width_emu: None,
                    ..Default::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::UnsupportedExistingLineFill {
            shape_id,
            kind: FillChoiceKind::Gradient,
        })
    );
}

#[test]
fn round_trip_shape_line_width_only_edit_succeeds_even_when_the_existing_line_fill_is_unrecognized()
{
    // Same id="10" fixture as the rejection test above -- a width-only
    // edit never inspects a:ln's own existing fill child at all, so it
    // must succeed even though a color edit against this same shape
    // would be rejected.
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 10);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(2000),
                    ..Default::default()
        },
    )
    .expect("a width-only edit must succeed even with an unrecognized existing line fill");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingLnGradFill");
    assert!(
        span.contains(r#"<a:ln w="2000">"#),
        "the width must be updated: {span}"
    );
    assert!(
        span.contains("gradFill"),
        "the unrecognized existing a:gradFill must survive untouched: {span}"
    );
}

#[test]
fn set_shape_line_and_reserialize_rejects_a_negative_width_after_finding_the_shape() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(-1),
                    ..Default::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::InvalidLineWidth {
            shape_id,
            width_emu: -1,
        })
    );
}

#[test]
fn set_shape_line_and_reserialize_rejects_an_invalid_hex_before_writing_anything() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("zzzzzz".to_string()),
            width_emu: None,
                    ..Default::default()
        },
    );
    assert_eq!(
        result,
        Err(EditError::InvalidLineColor {
            shape_id,
            rgb_hex: "zzzzzz".to_string(),
        })
    );
}

#[test]
fn set_shape_line_and_reserialize_with_no_fields_set_is_a_named_error_not_a_silent_noop() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result =
        set_shape_line_and_reserialize(&original, SLIDE_PART, shape_id, ShapeLineEdit::default());
    assert_eq!(result, Err(EditError::NoLineChangeRequested { shape_id }));
}

#[test]
fn set_shape_line_and_reserialize_rejects_a_shape_with_no_sppr_at_all() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11);

    let result = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(1000),
                    ..Default::default()
        },
    );
    assert_eq!(result, Err(EditError::ShapeHasNoSpPr { shape_id }));
}

#[test]
fn set_shape_line_and_reserialize_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_fill_line_slide();
    let bogus = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        bogus,
        ShapeLineEdit {
            rgb_hex: None,
            width_emu: Some(1000),
                    ..Default::default()
        },
    );
    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus }));
}

#[test]
fn round_trip_shape_line_on_a_totally_bare_sppr_inserts_xfrm_less_fresh_a_ln() {
    // id="13": a self-closing <p:spPr/> with nothing at all -- proves the
    // fresh-insert path degrades correctly with no a:xfrm/a:prstGeom/
    // fill to place relative to.
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 13);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("777777".to_string()),
            width_emu: Some(1234),
                    ..Default::default()
        },
    )
    .expect("edit must succeed even with a bare p:spPr");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "BareSpPr");
    assert!(
        span.contains(r#"<p:spPr><a:ln w="1234"><a:solidFill><a:srgbClr val="777777"/></a:solidFill></a:ln></p:spPr>"#),
        "a totally bare p:spPr must gain exactly the fresh a:ln, nothing else (no a:xfrm was \
         ever present or requested): {span}"
    );
}

#[test]
fn round_trip_shape_fill_on_a_totally_bare_sppr_inserts_fresh_solid_fill() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 13);

    let edited = set_shape_fill_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeFillEdit::Solid {
            rgb_hex: "334455".to_string(),
        },
    )
    .expect("edit must succeed even with a bare p:spPr");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "BareSpPr");
    assert!(
        span.contains(r#"<p:spPr><a:solidFill><a:srgbClr val="334455"/></a:solidFill></p:spPr>"#),
        "a totally bare p:spPr must gain exactly the fresh fill, nothing else: {span}"
    );
}

#[test]
fn round_trip_shape_line_leaves_sibling_shape_on_the_same_part_untouched() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("010203".to_string()),
            width_emu: Some(4321),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    // An untouched sibling's own span must be byte-for-byte identical --
    // see the shape-fill sibling test's own identical comment.
    let before_text = part_text_via_engine(&original, SLIDE_PART);
    let after_text = part_text_via_engine(&edited, SLIDE_PART);
    assert_eq!(
        shape_span(&before_text, "Sibling"),
        shape_span(&after_text, "Sibling"),
        "an untouched sibling's own p:spPr must be byte-for-byte identical"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_line_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_fill_line_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_line_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        ShapeLineEdit {
            rgb_hex: Some("102030".to_string()),
            width_emu: Some(500),
                    ..Default::default()
        },
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_FILL_LINE_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_FILL_LINE_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

// ----------------------------------------------- shape-shadow round trip

/// A slide with several shapes, each set up to exercise one distinct
/// shape-shadow scenario: `id="2"` `a:xfrm`+`a:prstGeom` only, no fill, no
/// `a:ln`, no `a:effectLst` (the "fresh-insert, nothing else present"
/// case, and separately the "`None` against an already-absent
/// `a:effectLst` is a byte-identical no-op" case); `id="3"` adds an
/// already-authored `a:effectLst` wrapping one `a:outerShdw`
/// (`336699`/50% alpha) (the "replace an existing shadow" case, and
/// separately the "remove an existing shadow via `None`" case); `id="4"`
/// `a:xfrm`+`a:prstGeom`+an already-authored `a:ln w="12700"` with NO fill
/// and NO `a:effectLst` (the "fresh-insert shadow must land AFTER an
/// already-existing `a:ln`" placement-order proof); `id="5"`
/// `a:xfrm`+`a:prstGeom`+an already-authored `a:solidFill` (`00FF00`), no
/// `a:ln`, no `a:effectLst` (the "fresh-insert shadow must land AFTER an
/// already-existing fill when there is no `a:ln`" placement-order proof);
/// `id="6"` an already-authored `a:effectDag` (the "existing effect choice
/// this primitive does not recognize" reject case, exercised both for a
/// `Some(shadow)` write and a `None` removal); `id="7"` a `p:sp` with no
/// `p:spPr` at all (the `EditError::ShapeHasNoSpPr` path, same adversarial-
/// but-real fixture shape [`SLIDE_FILL_LINE_XML`]'s own `id="11"` already
/// establishes); `id="8"` an untouched sibling with its own real fill/
/// line/shadow, used only to prove isolation; `id="9"` a totally empty
/// self-closing `<p:spPr/>` (no `a:xfrm`, no `a:prstGeom`, nothing) -- the
/// "fresh-insert shadow with absolutely nothing else present" baseline
/// case.
const SLIDE_SHADOW_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="NoEffectAtAll"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="ExistingShadow"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:effectLst><a:outerShdw blurRad="40000" dist="20000" dir="2700000"><a:srgbClr val="336699"><a:alpha val="50000"/></a:srgbClr></a:outerShdw></a:effectLst></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="EffectAfterExistingLn"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="12700"/></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="EffectAfterExistingFillNoLn"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="ExistingEffectDag"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:effectDag><a:outerShdw blurRad="1" dist="1" dir="1"><a:srgbClr val="000000"/></a:outerShdw></a:effectDag></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="7" name="NoSpPrAtAll"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="8" name="Sibling"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill><a:ln w="555"><a:solidFill><a:srgbClr val="123456"/></a:solidFill></a:ln><a:effectLst><a:outerShdw blurRad="5" dist="5" dir="5"><a:srgbClr val="111111"/></a:outerShdw></a:effectLst></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="BareSpPr"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></p:spTree></p:cSld></p:sld>"#;

fn tiny_pkg_with_shadow_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_SHADOW_XML),
    ])
}

fn sample_shadow_edit() -> ShapeShadowEdit {
    ShapeShadowEdit {
        rgb_hex: "112233".to_string(),
        alpha_pct1000: 60_000,
        blur_emu: 40_000,
        dist_emu: 23_000,
        direction_60kdeg: 2_700_000,
    }
}

#[test]
fn round_trip_shape_shadow_inserts_a_fresh_outer_shdw_when_absent() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "NoEffectAtAll");
    assert!(
        span.contains(
            r#"<a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="2700000"><a:srgbClr val="112233"><a:alpha val="60000"/></a:srgbClr></a:outerShdw></a:effectLst>"#
        ),
        "the fresh a:effectLst/a:outerShdw must now be present: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_shadow_fresh_insert_lands_after_an_already_existing_a_ln() {
    // id="4": a:xfrm + a:prstGeom + an already-existing a:ln, no fill and
    // no effectLst at all -- proves emit_sp_pr_effect's own fresh-insert
    // path places the new a:effectLst AFTER the pre-existing a:ln, per
    // ECMA's own EG_FillProperties?, ln?, EG_EffectProperties? sequence.
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "EffectAfterExistingLn");
    let ln_pos = span
        .find(r#"<a:ln w="12700""#)
        .expect("the pre-existing a:ln must still be present, byte-for-byte");
    let effect_pos = span
        .find("<a:effectLst>")
        .expect("the new a:effectLst must appear");
    assert!(
        ln_pos < effect_pos,
        "the pre-existing a:ln must stay BEFORE the freshly-inserted a:effectLst, not after -- \
         ln at {ln_pos}, effect at {effect_pos} in: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_shadow_fresh_insert_lands_after_an_already_existing_fill_when_no_ln() {
    // id="5": a:xfrm + a:prstGeom + an already-existing a:solidFill, no
    // a:ln and no effectLst at all -- proves the fresh-insert path still
    // lands correctly (after the fill) when a:ln itself is absent.
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "EffectAfterExistingFillNoLn");
    let fill_pos = span
        .find("00FF00")
        .expect("the pre-existing fill's own hex value must still be present, byte-for-byte");
    let effect_pos = span
        .find("<a:effectLst>")
        .expect("the new a:effectLst must appear");
    assert!(
        fill_pos < effect_pos,
        "the pre-existing a:solidFill must stay BEFORE the freshly-inserted a:effectLst, not \
         after -- fill at {fill_pos}, effect at {effect_pos} in: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_shadow_replaces_an_already_authored_shadow() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            rgb_hex: "ff8800".to_string(),
            alpha_pct1000: 75_000,
            blur_emu: 12_700,
            dist_emu: 6_350,
            direction_60kdeg: 5_400_000,
        }),
    )
    .expect("edit must succeed -- lowercase hex is accepted and normalized");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingShadow");
    assert!(
        span.contains(
            r#"<a:effectLst><a:outerShdw blurRad="12700" dist="6350" dir="5400000"><a:srgbClr val="FF8800"><a:alpha val="75000"/></a:srgbClr></a:outerShdw></a:effectLst>"#
        ),
        "the new shadow must replace the old one: {span}"
    );
    assert!(
        !span.contains("336699"),
        "the old shadow color must not survive: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_shadow_removes_an_already_authored_shadow() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_shape_shadow_and_reserialize(&original, SLIDE_PART, shape_id, None)
        .expect("edit must succeed");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "ExistingShadow");
    assert!(
        !span.contains("effectLst") && !span.contains("outerShdw"),
        "the a:effectLst must be gone entirely: {span}"
    );
    assert!(
        span.contains(r#"<a:prstGeom prst="rect">"#),
        "sibling content must survive the removal: {span}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_shape_shadow_and_reserialize_none_against_an_absent_shadow_is_a_byte_identical_no_op() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_shadow_and_reserialize(&original, SLIDE_PART, shape_id, None).expect(
        "None against a shape with no existing a:effectLst must succeed as a no-op, \
                 the same documented-no-op posture reorder_shape_z_order_and_reserialize's own \
                 already-first/last case establishes",
    );

    let before_text = part_text_via_engine(&original, SLIDE_PART);
    let after_text = part_text_via_engine(&edited, SLIDE_PART);
    assert_eq!(
        shape_span(&before_text, "NoEffectAtAll"),
        shape_span(&after_text, "NoEffectAtAll"),
        "a no-op shadow removal must leave the shape's own p:spPr byte-for-byte identical"
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_an_unrecognized_existing_effect_on_a_write() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    );
    assert_eq!(
        result,
        Err(EditError::UnsupportedExistingEffect { shape_id }),
        "an existing a:effectDag must be rejected, never silently overwritten"
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_an_unrecognized_existing_effect_on_a_removal() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 6);

    let result = set_shape_shadow_and_reserialize(&original, SLIDE_PART, shape_id, None);
    assert_eq!(
        result,
        Err(EditError::UnsupportedExistingEffect { shape_id }),
        "an existing a:effectDag must be rejected on a None removal too, never silently dropped"
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_an_invalid_hex_before_writing_anything() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            rgb_hex: "not-a-color".to_string(),
            ..sample_shadow_edit()
        }),
    );
    assert_eq!(
        result,
        Err(EditError::InvalidShadowColor {
            shape_id,
            rgb_hex: "not-a-color".to_string(),
        })
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_alpha_above_100_000() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            alpha_pct1000: 100_001,
            ..sample_shadow_edit()
        }),
    );
    assert_eq!(
        result,
        Err(EditError::InvalidShadowAlpha {
            shape_id,
            alpha_pct1000: 100_001,
        })
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_a_negative_blur() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            blur_emu: -1,
            ..sample_shadow_edit()
        }),
    );
    assert_eq!(
        result,
        Err(EditError::InvalidShadowBlur {
            shape_id,
            blur_emu: -1,
        })
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_a_negative_distance() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            dist_emu: -1,
            ..sample_shadow_edit()
        }),
    );
    assert_eq!(
        result,
        Err(EditError::InvalidShadowDistance {
            shape_id,
            dist_emu: -1,
        })
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_a_direction_at_a_full_circle() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(ShapeShadowEdit {
            direction_60kdeg: 21_600_000,
            ..sample_shadow_edit()
        }),
    );
    assert_eq!(
        result,
        Err(EditError::InvalidShadowDirection {
            shape_id,
            direction_60kdeg: 21_600_000,
        })
    );
}

#[test]
fn set_shape_shadow_and_reserialize_rejects_a_shape_with_no_sppr_at_all() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 7);

    let result = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    );
    assert_eq!(result, Err(EditError::ShapeHasNoSpPr { shape_id }));
}

#[test]
fn set_shape_shadow_and_reserialize_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_shadow_slide();
    let bogus = ObjectId::derive_shape(SLIDE_PART, 999);

    let result =
        set_shape_shadow_and_reserialize(&original, SLIDE_PART, bogus, Some(sample_shadow_edit()));
    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus }));
}

#[test]
fn round_trip_shape_shadow_leaves_sibling_shape_on_the_same_part_untouched() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed");

    // An untouched sibling's own span must be byte-for-byte identical --
    // the shape-fill/shape-line sections' own identical comment.
    let before_text = part_text_via_engine(&original, SLIDE_PART);
    let after_text = part_text_via_engine(&edited, SLIDE_PART);
    assert_eq!(
        shape_span(&before_text, "Sibling"),
        shape_span(&after_text, "Sibling"),
        "an untouched sibling's own p:spPr must be byte-for-byte identical"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn round_trip_shape_shadow_on_a_totally_bare_sppr_inserts_fresh_effect_lst() {
    // id="9": a self-closing <p:spPr/> with nothing at all -- proves the
    // fresh-insert path degrades correctly with no a:xfrm/a:prstGeom/fill/
    // a:ln to place relative to.
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 9);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed even with a bare p:spPr");

    let text = part_text_via_engine(&edited, SLIDE_PART);
    let span = shape_span(&text, "BareSpPr");
    assert!(
        span.contains(
            r#"<p:spPr><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="2700000"><a:srgbClr val="112233"><a:alpha val="60000"/></a:srgbClr></a:outerShdw></a:effectLst></p:spPr>"#
        ),
        "a totally bare p:spPr must gain exactly the fresh effect list, nothing else: {span}"
    );
}

#[test]
fn round_trip_shape_shadow_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_shadow_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_shape_shadow_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        Some(sample_shadow_edit()),
    )
    .expect("edit must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package.part(SLIDE_PART).expect("part present").bytes();

    let original_declaration = SLIDE_SHADOW_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_SHADOW_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

// -------------------------------------------- paragraph-alignment edit tests
//
// `set_paragraph_alignment_and_reserialize`'s own round-trip coverage: the
// write-side counterpart of the already-shipped, already-tested `a:pPr@algn`
// READ side (`xenon_core::text::resolve_slide_paragraph_aligns`). Every
// fixture/helper above this section is untouched by this addition.

/// A slide proving the "`a:pPr` already exists, and is well-formed" shapes
/// [`tiny_pkg_with_para_slide`]'s own fixture cannot (none of ITS
/// paragraphs author `a:pPr` at all -- exactly the "no existing a:pPr"
/// shape this cluster's own fresh-insert tests below reuse it for
/// instead). Deliberately **excludes** the unparseable-`a:pPr`/no-`p:txBody`
/// shapes [`SLIDE_PARA_ALIGN_INVALID_XML`] below covers instead -- kept
/// separate so a re-lift of THIS part, after editing `Styled`/`Bare`, never
/// re-encounters an unrelated, pre-existing "unparseable" diagnostic from a
/// sibling shape that was never touched by the edit under test.
///
/// - `id="2"` `Styled`: one paragraph with an already-authored
///   `<a:pPr algn="l" marL="457200"><a:buNone/></a:pPr>` -- `@algn` to
///   replace/remove, plus a non-`@algn` attribute and a bullet child that
///   must both survive untouched (this primitive's own single-attribute
///   scope, module doc comment of `xenon_model::edit`).
/// - `id="3"` `Bare`: one paragraph with an attribute-EMPTY `<a:pPr/>` --
///   proves inserting `@algn` as a genuinely NEW attribute onto an
///   existing element is handled distinctly from both the "replace an
///   already-authored `@algn`" and "no `a:pPr` element at all" cases.
/// - `id="4"` `Sibling`: a plain paragraph with no `a:pPr`, for the
///   blast-radius checks.
const SLIDE_PARA_ALIGN_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Styled"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr algn="l" marL="457200"><a:buNone/></a:pPr><a:r><a:t>Styled</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Bare"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr/><a:r><a:t>Bare</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Sibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Untouched</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_para_align_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_PARA_ALIGN_XML),
    ])
}

/// A second, separate slide holding only the two DELIBERATELY-invalid
/// shapes [`SLIDE_PARA_ALIGN_XML`] above excludes -- see that constant's
/// own doc comment for why they must not share a part with the
/// well-formed fixture.
///
/// - `id="2"` `BadAlgn`: one paragraph with `<a:pPr algn="bogus" .../>` --
///   an unrecognized `@algn` value fails [`xenon_model::lift`]'s own
///   attribute trial for the WHOLE `a:pPr` (not just that one attribute),
///   so [`ParaProps`] reads `None` here despite a real `a:pPr` element
///   being present in the source -- exactly the
///   [`EditError::ParagraphHasUnparseableProperties`] guard this fixture
///   exists to exercise.
/// - `id="3"` `NoBody`: no `p:txBody` at all.
const SLIDE_PARA_ALIGN_INVALID_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="BadAlgn"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr algn="bogus" marL="123456"/><a:r><a:t>BadAlgn</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="NoBody"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_para_align_invalid_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_PARA_ALIGN_INVALID_XML),
    ])
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`) and return the target TOP-LEVEL shape's
/// own `paragraph_index` paragraph's fully lifted `a:pPr` -- `None` when
/// the paragraph has none (or [`lift_part`]'s own attribute trial failed
/// on it) -- enough to assert `@algn` alongside every other attribute/
/// child this primitive must leave untouched (`@marL`, `a:buNone`, …) in
/// one call.
fn resolve_paragraph_props_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
) -> Option<ParaProps> {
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
        .props
        .clone()
}

/// The group-nested counterpart of [`resolve_paragraph_props_via_engine`],
/// via [`resolve_shape_node_at_any_depth`] (the same `ModelIndex`-backed
/// any-depth lookup the group-nested run-style/run-text/shape-transform/
/// paragraph-lifecycle tests above already use).
fn resolve_nested_paragraph_props_via_engine(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: usize,
) -> Option<ParaProps> {
    let node = resolve_shape_node_at_any_depth(pptx_bytes, part_name, shape_id);
    let ShapeNode::Shape(shape) = &node else {
        panic!("shape {shape_id:?}: expected ShapeNode::Shape, got a different variant");
    };
    shape
        .body
        .as_ref()
        .expect("shape still has a text body")
        .paragraphs[paragraph_index]
        .props
        .clone()
}

/// Extract one named part's decompressed bytes via the engine's own real
/// read path -- used by the true byte-level no-op tests below (an
/// `align: None` request against a paragraph with no `@algn` reachable at
/// all must not touch a single byte of the part).
fn part_bytes_via_engine(pptx_bytes: &[u8], part_name: &str) -> Vec<u8> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("bytes must open");
    package
        .part(part_name)
        .expect("part present")
        .bytes()
        .to_vec()
}

#[test]
fn set_paragraph_alignment_inserts_a_fresh_ppr_when_none_existed() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let centered = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        1,
        Some(AlignKind::Center),
    )
    .expect("setting alignment on a paragraph with no existing a:pPr must succeed");
    assert_eq!(
        resolve_paragraph_props_via_engine(&centered, SLIDE_PART, shape_id, 1)
            .and_then(|p| p.align),
        Some(AlignKind::Center)
    );
    // Every other paragraph of the same shape survives untouched -- the
    // fresh a:pPr lands on paragraph 1 alone.
    assert_eq!(
        resolve_paragraph_texts_via_engine(&centered, SLIDE_PART, shape_id),
        vec!["First", "Second", "Third"]
    );
    assert_eq!(
        resolve_paragraph_props_via_engine(&centered, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.align),
        None
    );
    assert_eq!(
        resolve_paragraph_props_via_engine(&centered, SLIDE_PART, shape_id, 2)
            .and_then(|p| p.align),
        None
    );
    // A wholly separate sibling shape is untouched.
    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 4);
    assert_eq!(
        resolve_paragraph_props_via_engine(&centered, SLIDE_PART, sibling_id, 0)
            .and_then(|p| p.align),
        None
    );
    assert_only_named_part_changed(&original, &centered, SLIDE_PART);

    // A second, independent call against the solo-paragraph shape proves
    // this isn't specific to AlignKind::Center or to a multi-paragraph
    // shape.
    let solo_id = ObjectId::derive_shape(SLIDE_PART, 3);
    let righted = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        solo_id,
        0,
        Some(AlignKind::Right),
    )
    .expect("setting alignment on a solo paragraph must succeed");
    assert_eq!(
        resolve_paragraph_props_via_engine(&righted, SLIDE_PART, solo_id, 0).and_then(|p| p.align),
        Some(AlignKind::Right)
    );
    assert_only_named_part_changed(&original, &righted, SLIDE_PART);
}

#[test]
fn set_paragraph_alignment_none_on_a_ppr_less_paragraph_is_a_byte_level_noop() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_paragraph_alignment_and_reserialize(&original, SLIDE_PART, shape_id, 0, None)
        .expect("clearing alignment that was never set must still succeed");

    assert_eq!(
        part_bytes_via_engine(&edited, SLIDE_PART),
        part_bytes_via_engine(&original, SLIDE_PART),
        "align: None against a paragraph with no a:pPr at all must not change a single byte"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_alignment_replaces_an_existing_algn_preserving_other_attrs_and_children() {
    let original = tiny_pkg_with_para_align_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Right),
    )
    .expect("replacing an existing algn must succeed");

    let props = resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
        .expect("a:pPr must still be present and typed after the edit");
    assert_eq!(props.align, Some(AlignKind::Right));
    assert_eq!(
        props.margin_l,
        Some(457_200),
        "marL must survive untouched -- this primitive only ever rewrites @algn"
    );
    assert!(
        props.bullet.is_some(),
        "the a:buNone child must survive untouched"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_alignment_none_removes_an_existing_algn_preserving_other_attrs_and_children() {
    let original = tiny_pkg_with_para_align_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_paragraph_alignment_and_reserialize(&original, SLIDE_PART, shape_id, 0, None)
        .expect("removing an existing algn must succeed");

    let props = resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
        .expect("a:pPr must still be present and typed after the edit");
    assert_eq!(props.align, None);
    assert_eq!(props.margin_l, Some(457_200));
    assert!(props.bullet.is_some());
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_alignment_sets_algn_onto_an_existing_attribute_empty_ppr() {
    let original = tiny_pkg_with_para_align_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Justify),
    )
    .expect("setting algn onto an attribute-empty a:pPr must succeed");

    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0).and_then(|p| p.align),
        Some(AlignKind::Justify)
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_alignment_rejects_an_unparseable_existing_ppr_when_setting_a_value() {
    let original = tiny_pkg_with_para_align_invalid_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Center),
    );

    assert_eq!(
        result,
        Err(EditError::ParagraphHasUnparseableProperties {
            shape_id,
            paragraph_index: 0,
        })
    );
}

#[test]
fn set_paragraph_alignment_none_against_an_unparseable_existing_ppr_is_still_a_harmless_noop() {
    let original = tiny_pkg_with_para_align_invalid_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_paragraph_alignment_and_reserialize(&original, SLIDE_PART, shape_id, 0, None)
        .expect(
            "align: None must never need the ParagraphHasUnparseableProperties guard -- there \
             is nothing for this primitive to insert",
        );

    assert_eq!(
        part_bytes_via_engine(&edited, SLIDE_PART),
        part_bytes_via_engine(&original, SLIDE_PART),
        "align: None must not touch a single byte, even against an unparseable a:pPr"
    );
}

#[test]
fn set_paragraph_alignment_rejects_a_shape_with_no_text_body() {
    let original = tiny_pkg_with_para_align_invalid_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let result = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Left),
    );

    assert_eq!(result, Err(EditError::ShapeHasNoTextBody { shape_id }));
}

#[test]
fn set_paragraph_alignment_rejects_an_out_of_range_paragraph_index() {
    let original = tiny_pkg_with_para_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let result = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        5,
        Some(AlignKind::Left),
    );

    assert_eq!(
        result,
        Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index: 5,
        })
    );
}

#[test]
fn set_paragraph_alignment_rejects_an_unknown_shape_id() {
    let original = tiny_pkg_with_para_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        bogus_id,
        0,
        Some(AlignKind::Left),
    );

    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id: bogus_id }));
}

#[test]
fn round_trip_group_nested_two_levels_deep_paragraph_alignment_edit() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 14);

    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Distribute),
    )
    .expect("a paragraph-alignment edit on a shape two p:grpSp levels deep must succeed");

    assert_eq!(
        resolve_nested_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.align),
        Some(AlignKind::Distribute)
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// ------------------------------------------------------- title-placeholder tests

/// A layout carrying its own title placeholder, `cNvPr id="2"`, no `idx`
/// attribute at all -- mirrors `corpus/00_smoke/one-title.pptx`'s own
/// `ppt/slideLayouts/slideLayout1.xml` (confirmed against the real fixture
/// before writing this), trimmed to the minimum this crate's own lift
/// cares about. `a:xfrm` is real and non-degenerate (unlike
/// `tiny_pkg_with_slide`'s own bare `<p:spPr/>` shapes) so a future test
/// could assert inherited position numerically, the same reason
/// `GROUP_SLIDE_XML`'s own doc comment already gives for its shapes.
const TITLE_SLIDE_LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="457200"/><a:ext cx="10363200" cy="1143000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;

/// A layout with no shapes at all -- mirrors every OTHER real
/// `corpus/00_smoke/*.pptx` fixture's own "Blank"-named layout (confirmed
/// against `ascii-text.pptx`/`minimal.pptx`/`three-slides.pptx` before
/// writing this): [`add_title_and_reserialize`]'s own
/// [`EditError::LayoutHasNoTitlePlaceholder`] fixture.
const BLANK_SLIDE_LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sldLayout>"#;

/// `ppt/slides/_rels/slide1.xml.rels`: slide 1's own `slideLayout`
/// relationship, pointing at whichever `ppt/slideLayouts/slideLayout1.xml`
/// [`tiny_pkg_with_slide_layout`] is handed.
const SLIDE1_RELS_TO_LAYOUT1_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#;

/// Slide 1 already carrying its OWN title placeholder, `cNvPr id="2"`,
/// with an EMPTY paragraph (`a:endParaRPr` only, no `a:r`) -- mirrors a
/// title placeholder a real authoring tool leaves untouched on an unfilled
/// slide. [`add_title_and_reserialize`]'s own "already has a title, fill
/// it" branch, the no-existing-run sub-case.
const SLIDE_WITH_EMPTY_TITLE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

/// Slide 1 already carrying a title placeholder WITH existing text `Old
/// Title` -- [`add_title_and_reserialize`]'s own "already has a title,
/// REPLACE its text" sub-case (not fill-empty).
const SLIDE_WITH_TEXT_TITLE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>Old Title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

/// Like [`CT_XML`], plus an `Override` for
/// `ppt/slideLayouts/slideLayout1.xml`'s own real content type -- needed
/// here (unlike every OTHER fixture in this file) because
/// [`tiny_pkg_with_slide_layout`]'s own layout part is the first, in this
/// whole test file, to be the NAVIGABLE TARGET of a `slideLayout`-typed
/// relationship: `xenon_model::package::Package::open`'s own A14 role
/// check (`role_of`/`expected_content_type`) cross-checks a navigable
/// part's role (derived from the relationship `Type` that reaches it)
/// against its OWN declared content type, and [`CT_XML`]'s blanket
/// `<Default Extension="xml" ContentType="application/xml"/>` -- fine for
/// every part nothing else's own rels ever points AT -- fails that check
/// for this one part alone, surfacing as an `InvalidValue` diagnostic
/// [`lift_edited`]/[`part_text_via_engine`]'s own `diagnostics().is_empty()`
/// assertion would otherwise (correctly) catch.
const CT_XML_WITH_SLIDE_LAYOUT: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
</Types>"#;

/// Like [`tiny_pkg_with_slide`], but with a slide-layout relationship
/// chain attached: slide 1 -> `ppt/slides/_rels/slide1.xml.rels` ->
/// `ppt/slideLayouts/slideLayout1.xml` -- the multi-part shape
/// [`add_title_and_reserialize`] is the first entry point in this module
/// to actually need (its own doc comment: "reads up to THREE parts").
fn tiny_pkg_with_slide_layout(slide_xml: &[u8], layout_xml: &[u8]) -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML_WITH_SLIDE_LAYOUT),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            SLIDE1_RELS_TO_LAYOUT1_XML,
        ),
        ("ppt/slideLayouts/slideLayout1.xml", layout_xml),
    ])
}

#[test]
fn add_title_creates_a_fresh_placeholder_with_no_xfrm_when_slide_has_none() {
    // SLIDE1_XML already carries two plain shapes (cNvPr id 2/3, no
    // p:ph) -- proves the new title lands AFTER them, untouched.
    let original = tiny_pkg_with_slide_layout(SLIDE1_XML, TITLE_SLIDE_LAYOUT_XML);

    let (edited, shape_id) =
        add_title_and_reserialize(&original, SLIDE_PART, "Hello Title".to_string())
            .expect("layout has a title placeholder; slide has none yet -- must succeed");

    assert_eq!(
        shape_id,
        ObjectId::derive_shape(SLIDE_PART, 4),
        "minted id must be one past the highest existing cNvPr id (3)"
    );

    let lifted = lift_edited(&edited, SLIDE_PART);
    assert_eq!(
        lifted.tree.shapes.len(),
        3,
        "the two original shapes plus the freshly-appended title, nothing more"
    );
    let title = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.id == shape_id => Some(s),
            _ => None,
        })
        .expect("freshly-minted title shape must resolve after re-lift");

    assert_eq!(
        title.ph.as_ref().map(|p| p.ph_type.as_deref()),
        Some(Some("title")),
        "must carry p:ph type=\"title\""
    );
    assert_eq!(
        title.ph.as_ref().and_then(|p| p.idx),
        None,
        "a fresh title placeholder must carry no idx at all"
    );
    assert!(
        title.sp_pr.is_none() || title.sp_pr.as_ref().unwrap().xfrm.is_none(),
        "a fresh title placeholder must author NO a:xfrm at all -- position must come from \
         the layout chain at render time, not be authored on the slide shape"
    );
    let text: String = title
        .body
        .as_ref()
        .expect("fresh title has a p:txBody")
        .paragraphs[0]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(text, "Hello Title");

    // The two pre-existing shapes must be completely untouched.
    let before_text = part_text_via_engine(&original, SLIDE_PART);
    let after_text = part_text_via_engine(&edited, SLIDE_PART);
    assert_eq!(
        shape_span(&before_text, "TextBox 1"),
        shape_span(&after_text, "TextBox 1"),
        "shape id=2's own span must be byte-for-byte identical"
    );
    assert_eq!(
        shape_span(&before_text, "TextBox 2"),
        shape_span(&after_text, "TextBox 2"),
        "shape id=3's own span must be byte-for-byte identical"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn add_title_fills_an_existing_empty_title_in_place_not_a_duplicate() {
    let original = tiny_pkg_with_slide_layout(SLIDE_WITH_EMPTY_TITLE_XML, TITLE_SLIDE_LAYOUT_XML);
    let existing_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let (edited, shape_id) =
        add_title_and_reserialize(&original, SLIDE_PART, "New Title".to_string())
            .expect("must succeed");

    assert_eq!(
        shape_id, existing_id,
        "the EXISTING shape's own id must be returned, not a freshly-minted one"
    );

    let lifted = lift_edited(&edited, SLIDE_PART);
    assert_eq!(
        lifted.tree.shapes.len(),
        1,
        "exactly one shape -- the existing title updated in place, never a second, \
         duplicate title placeholder"
    );
    let title = match &lifted.tree.shapes[0] {
        ShapeNode::Shape(s) => s,
        other => panic!("expected a Shape, got {other:?}"),
    };
    let text: String = title.body.as_ref().unwrap().paragraphs[0]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(text, "New Title");

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn add_title_replaces_existing_title_text_rather_than_appending_a_second_run() {
    let original = tiny_pkg_with_slide_layout(SLIDE_WITH_TEXT_TITLE_XML, TITLE_SLIDE_LAYOUT_XML);
    let existing_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let (edited, shape_id) =
        add_title_and_reserialize(&original, SLIDE_PART, "New Title".to_string())
            .expect("must succeed");
    assert_eq!(shape_id, existing_id);

    let lifted = lift_edited(&edited, SLIDE_PART);
    assert_eq!(lifted.tree.shapes.len(), 1);
    let title = match &lifted.tree.shapes[0] {
        ShapeNode::Shape(s) => s,
        other => panic!("expected a Shape, got {other:?}"),
    };
    let body = title.body.as_ref().unwrap();
    assert_eq!(
        body.paragraphs.len(),
        1,
        "must still be exactly one paragraph -- the old one replaced, not a second appended"
    );
    let text: String = body.paragraphs[0]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(
        text, "New Title",
        "the old \"Old Title\" text must be completely gone, not merely appended to"
    );

    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn add_title_errors_when_the_layout_has_no_title_placeholder_at_all() {
    let original = tiny_pkg_with_slide_layout(SLIDE1_XML, BLANK_SLIDE_LAYOUT_XML);

    let result = add_title_and_reserialize(&original, SLIDE_PART, "Hello".to_string());

    assert_eq!(
        result,
        Err(EditError::LayoutHasNoTitlePlaceholder {
            part_name: SLIDE_PART.to_string(),
            layout_part_name: "/ppt/slideLayouts/slideLayout1.xml".to_string(),
        }),
        "a Blank layout with no p:ph type=\"title\" shape must be a clean, named error, never \
         a fabricated placeholder position"
    );
}

#[test]
fn add_title_errors_when_the_slide_has_no_layout_relationship_at_all() {
    // tiny_pkg_with_slide() has no slide _rels part and no layout part at
    // all -- the pre-existing 4-part fixture every earlier primitive in
    // this module already uses.
    let original = tiny_pkg_with_slide();

    let result = add_title_and_reserialize(&original, SLIDE_PART, "Hello".to_string());

    assert_eq!(
        result,
        Err(EditError::SlideLayoutNotFound {
            part_name: SLIDE_PART.to_string(),
        })
    );
}

#[test]
fn add_title_rejects_illegal_xml_control_char_before_opening_pptx_bytes() {
    // Garbage bytes -- proves the text check runs before the container is
    // ever opened, the same "checked before pptx_bytes is even opened"
    // idiom the other create/insert-path validation tests in this module
    // already establish (see add_shape's own InvalidShapeText test).
    let garbage_bytes = b"not a zip file at all".to_vec();

    let result = add_title_and_reserialize(&garbage_bytes, SLIDE_PART, "bad\u{0}text".to_string());

    assert_eq!(result, Err(EditError::InvalidTitleText));
}

#[test]
fn add_title_unknown_part_name_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_slide_layout(SLIDE1_XML, TITLE_SLIDE_LAYOUT_XML);

    let result = add_title_and_reserialize(&original, "/ppt/slides/slide99.xml", "Hi".to_string());

    assert_eq!(
        result,
        Err(EditError::PartNotFound {
            name: "/ppt/slides/slide99.xml".to_string()
        })
    );
}

// ------------------------------------------------------- paragraph-bullet path

/// Slide for [`set_paragraph_bullet_and_reserialize`].
///
/// - `id="2"` `NoPPr`: one paragraph, no `a:pPr` at all -- the fresh-insert
///   case ([`crate::emit::synthesize_fresh_p_pr_xml`]'s own target).
/// - `id="3"` `WithSpacingFontTabs`: an already-existing `a:pPr` with
///   `a:lnSpc`/`a:buFont`/`a:tabLst` but NO bullet-choice child yet -- the
///   load-bearing schema-ORDER case: a freshly-inserted bullet child must
///   land strictly between `a:buFont` and `a:tabLst`, neither pushed to the
///   front nor the back of `a:pPr`'s other typed children.
/// - `id="4"` `WithExistingBuChar`: an already-existing `a:pPr` with
///   `@marL`, an `a:spcBef` child, AND an existing `<a:buChar char="-"/>`
///   -- the REPLACE case: `@marL`/`a:spcBef` must survive untouched while
///   only the bullet child itself changes.
/// - `id="5"` `Sibling`: a plain paragraph with no `a:pPr`, for blast-radius
///   checks.
const SLIDE_BULLET_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="NoPPr"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>NoPPr</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="WithSpacingFontTabs"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr><a:lnSpc><a:spcPct val="150000"/></a:lnSpc><a:buFont typeface="Arial"/><a:tabLst><a:tab pos="914400" algn="l"/></a:tabLst></a:pPr><a:r><a:t>Styled</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="WithExistingBuChar"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr marL="228600"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:buChar char="-"/></a:pPr><a:r><a:t>Bulleted</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="Sibling"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Untouched</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_bullet_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_BULLET_XML),
    ])
}

/// A second, separate slide holding the deliberately-invalid shape
/// [`SLIDE_BULLET_XML`] above excludes -- kept separate for the identical
/// reason [`SLIDE_PARA_ALIGN_INVALID_XML`]'s own doc comment states: a
/// re-lift of an untouched sibling must never surface an unrelated,
/// pre-existing "unparseable" diagnostic.
///
/// `id="2"` `BadPPr`: `<a:pPr algn="bogus"/>` -- the exact same
/// unrecognized-`@algn` trick [`SLIDE_PARA_ALIGN_INVALID_XML`] already
/// proved fails [`xenon_model::lift`]'s own attribute trial for the WHOLE
/// `a:pPr` (not just `@algn`), leaving [`ParaProps`] `None` despite a real
/// `a:pPr` element being present in the source -- exactly the
/// [`EditError::ParagraphBulletHasUnparseableProperties`] guard this
/// fixture exists to exercise.
const SLIDE_BULLET_INVALID_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="BadPPr"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr algn="bogus"/><a:r><a:t>BadPPr</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

fn tiny_pkg_with_bullet_invalid_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_BULLET_INVALID_XML),
    ])
}

/// Extract one named part's decompressed bytes as a UTF-8 `String` via the
/// engine's own real read path -- used by this section's own byte-position
/// (schema-order) assertions, the same ad hoc pattern
/// `round_trip_shape_line_fresh_insert_lands_after_an_already_existing_fill`
/// already establishes for the identical concern one primitive over.
fn part_text_via_engine_owned(pptx_bytes: &[u8], part_name: &str) -> String {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("bytes must open");
    let bytes = package
        .part(part_name)
        .expect("part present")
        .bytes()
        .to_vec();
    String::from_utf8(bytes).expect("valid utf8")
}

#[test]
fn set_paragraph_bullet_inserts_a_fresh_ppr_when_none_existed() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
    )
    .expect("setting a bullet on a paragraph with no existing a:pPr must succeed");

    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::Char("\u{2022}".to_string()))
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_bullet_none_on_a_ppr_less_paragraph_writes_an_explicit_bu_none_marker() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::None,
    )
    .expect("must succeed");

    let text = part_text_via_engine_owned(&edited, SLIDE_PART);
    assert!(
        text.contains("<a:buNone/>"),
        "an explicit <a:buNone/> marker must be authored, not merely 'no a:pPr at all': {text}"
    );
    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::None)
    );
}

#[test]
fn set_paragraph_bullet_autonum_writes_the_correct_type_attribute() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::AutoNum {
            scheme: "arabicPeriod".to_string(),
        },
    )
    .expect("must succeed");

    let text = part_text_via_engine_owned(&edited, SLIDE_PART);
    assert!(
        text.contains(r#"<a:buAutoNum type="arabicPeriod"/>"#),
        "got: {text}"
    );
    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::AutoNum {
            scheme: "arabicPeriod".to_string(),
            start_at: None
        })
    );
}

#[test]
fn set_paragraph_bullet_fresh_insert_into_an_existing_ppr_lands_between_bu_font_and_tab_lst() {
    // id="3": a:pPr already has a:lnSpc + a:buFont + a:tabLst, but no
    // bullet-choice child at all -- proves emit_para_props_with_bullet's
    // own "before"/bullet/"after" split places the fresh bullet strictly
    // between the bullet-font choice group and a:tabLst, matching ECMA
    // CT_TextParagraphProperties's own fixed sequence -- neither pushed to
    // the very front (ahead of a:lnSpc/a:buFont, wrong) nor the very back
    // via a naive ordinal sort (ordinal: None sorts last, also wrong).
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3); // WithSpacingFontTabs

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '*' },
    )
    .expect("must succeed");

    let text = part_text_via_engine_owned(&edited, SLIDE_PART);
    let lnspc_pos = text
        .find("<a:lnSpc>")
        .expect("the pre-existing a:lnSpc must still be present");
    let bufont_pos = text
        .find(r#"<a:buFont typeface="Arial"/>"#)
        .expect("the pre-existing a:buFont must still be present, byte-for-byte");
    let bullet_pos = text
        .find(r#"<a:buChar char="*"/>"#)
        .expect("the freshly-inserted a:buChar must appear");
    let tablst_pos = text
        .find("<a:tabLst>")
        .expect("the pre-existing a:tabLst must still be present");
    assert!(
        lnspc_pos < bufont_pos && bufont_pos < bullet_pos && bullet_pos < tablst_pos,
        "expected order lnSpc < buFont < buChar < tabLst -- got lnSpc={lnspc_pos} \
         buFont={bufont_pos} buChar={bullet_pos} tabLst={tablst_pos} in: {text}"
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

#[test]
fn set_paragraph_bullet_replaces_an_existing_char_bullet_preserving_marl_and_spcbef() {
    // id="4": a:pPr already has @marL, a:spcBef, and an existing
    // <a:buChar char="-"/> -- proves the REPLACE path (bullet_ordinal:
    // Some) leaves everything else in a:pPr completely untouched, only the
    // bullet-choice child itself changing, and never leaves TWO bullet
    // children behind.
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4); // WithExistingBuChar

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::AutoNum {
            scheme: "romanUcPeriod".to_string(),
        },
    )
    .expect("must succeed");

    let text = part_text_via_engine_owned(&edited, SLIDE_PART);
    assert!(text.contains(r#"marL="228600""#), "got: {text}");
    assert!(text.contains("<a:spcBef>"), "got: {text}");
    assert!(
        !text.contains("a:buChar"),
        "the old a:buChar must be gone entirely, not left alongside the new choice: {text}"
    );
    assert!(
        text.contains(r#"<a:buAutoNum type="romanUcPeriod"/>"#),
        "got: {text}"
    );

    let props = resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
        .expect("a:pPr must still be present and parseable");
    assert_eq!(props.margin_l, Some(228_600));
    assert_eq!(
        props.bullet.map(|b| b.kind),
        Some(BulletKind::AutoNum {
            scheme: "romanUcPeriod".to_string(),
            start_at: None
        })
    );
}

#[test]
fn set_paragraph_bullet_none_replaces_an_existing_char_bullet() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4); // WithExistingBuChar

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::None,
    )
    .expect("must succeed");

    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::None),
        "the bullet glyph must now be gone (a:buNone), replacing the prior a:buChar"
    );
}

#[test]
fn set_paragraph_bullet_char_escapes_and_round_trips_a_quote_ampersand_and_lt() {
    for ch in ['"', '&', '<', '\''] {
        let original = tiny_pkg_with_bullet_slide();
        let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

        let edited = set_paragraph_bullet_and_reserialize(
            &original,
            SLIDE_PART,
            shape_id,
            0,
            ParagraphBulletEdit::Char { ch },
        )
        .unwrap_or_else(|e| panic!("ch={ch:?} must be accepted: {e}"));

        assert_eq!(
            resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
                .and_then(|p| p.bullet)
                .map(|b| b.kind),
            Some(BulletKind::Char(ch.to_string())),
            "ch={ch:?} must round-trip through the real read path exactly"
        );
    }
}

#[test]
fn set_paragraph_bullet_char_escapes_and_round_trips_tab_lf_and_cr() {
    // XML 1.0 section 3.3.3's own attribute-value normalization silently
    // collapses a LITERAL tab/LF/CR in an attribute value to a plain space
    // -- proves push_escaped_attr_char's own numeric-character-reference
    // fallback for these three actually prevents that corruption.
    for ch in ['\t', '\n', '\r'] {
        let original = tiny_pkg_with_bullet_slide();
        let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

        let edited = set_paragraph_bullet_and_reserialize(
            &original,
            SLIDE_PART,
            shape_id,
            0,
            ParagraphBulletEdit::Char { ch },
        )
        .unwrap_or_else(|e| panic!("ch={ch:?} must be accepted: {e}"));

        assert_eq!(
            resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
                .and_then(|p| p.bullet)
                .map(|b| b.kind),
            Some(BulletKind::Char(ch.to_string())),
            "ch={ch:?} must round-trip through the real read path exactly, not degrade to a space"
        );
    }
}

#[test]
fn set_paragraph_bullet_char_rejects_an_illegal_control_character_before_opening_pptx_bytes() {
    let garbage_bytes = b"not a zip file at all".to_vec();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_paragraph_bullet_and_reserialize(
        &garbage_bytes,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '\u{0}' },
    );

    assert_eq!(
        result,
        Err(EditError::InvalidBulletChar {
            shape_id,
            paragraph_index: 0,
            ch: '\u{0}',
        })
    );
}

#[test]
fn set_paragraph_bullet_autonum_rejects_an_unknown_scheme_before_opening_pptx_bytes() {
    let garbage_bytes = b"not a zip file at all".to_vec();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_paragraph_bullet_and_reserialize(
        &garbage_bytes,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::AutoNum {
            scheme: "bogusScheme".to_string(),
        },
    );

    assert_eq!(
        result,
        Err(EditError::InvalidAutoNumScheme {
            shape_id,
            paragraph_index: 0,
            scheme: "bogusScheme".to_string(),
        })
    );
}

#[test]
fn set_paragraph_bullet_autonum_is_case_sensitive_and_rejects_a_wrong_case_variant() {
    let garbage_bytes = b"not a zip file at all".to_vec();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let result = set_paragraph_bullet_and_reserialize(
        &garbage_bytes,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::AutoNum {
            scheme: "ArabicPeriod".to_string(),
        },
    );

    assert_eq!(
        result,
        Err(EditError::InvalidAutoNumScheme {
            shape_id,
            paragraph_index: 0,
            scheme: "ArabicPeriod".to_string(),
        })
    );
}

#[test]
fn set_paragraph_bullet_autonum_accepts_a_representative_sample_of_the_41_named_schemes() {
    // Not exhaustive over all 41 (AUTONUM_SCHEMES is a private edit.rs
    // constant, not reachable from this external test crate) -- spot-checks
    // the first, last, a common, and an obscure member instead.
    for scheme in [
        "alphaLcParenBoth",
        "hindiAlpha1Period",
        "arabicPeriod",
        "ea1JpnKorPeriod",
    ] {
        let original = tiny_pkg_with_bullet_slide();
        let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

        let edited = set_paragraph_bullet_and_reserialize(
            &original,
            SLIDE_PART,
            shape_id,
            0,
            ParagraphBulletEdit::AutoNum {
                scheme: scheme.to_string(),
            },
        )
        .unwrap_or_else(|e| panic!("scheme={scheme:?} must be accepted: {e}"));

        assert_eq!(
            resolve_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
                .and_then(|p| p.bullet)
                .map(|b| b.kind),
            Some(BulletKind::AutoNum {
                scheme: scheme.to_string(),
                start_at: None
            })
        );
    }
}

#[test]
fn set_paragraph_bullet_rejects_an_out_of_range_paragraph_index() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr has exactly 1 paragraph

    let result = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        1,
        ParagraphBulletEdit::None,
    );

    assert_eq!(
        result,
        Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index: 1,
        })
    );
}

#[test]
fn set_paragraph_bullet_unknown_shape_id_is_a_clean_error_not_a_panic() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let result = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::None,
    );

    assert_eq!(result, Err(EditError::ShapeNotFound { shape_id }));
}

#[test]
fn set_paragraph_bullet_rejects_an_unparseable_existing_ppr() {
    let original = tiny_pkg_with_bullet_invalid_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // BadPPr

    let result = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '-' },
    );

    assert_eq!(
        result,
        Err(EditError::ParagraphBulletHasUnparseableProperties {
            shape_id,
            paragraph_index: 0,
        })
    );
}

#[test]
fn set_paragraph_bullet_leaves_sibling_shapes_untouched() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // NoPPr

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
    )
    .expect("must succeed");

    let sibling_id = ObjectId::derive_shape(SLIDE_PART, 5); // Sibling
    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, sibling_id, 0),
        None,
        "the untouched sibling paragraph must still have no a:pPr at all"
    );
    let other_id = ObjectId::derive_shape(SLIDE_PART, 4); // WithExistingBuChar
    assert_eq!(
        resolve_paragraph_props_via_engine(&edited, SLIDE_PART, other_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::Char("-".to_string())),
        "an entirely different shape's own pre-existing bullet must be untouched"
    );
}

#[test]
fn set_paragraph_bullet_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_bullet_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
    )
    .expect("must succeed");

    let opc_limits = OpcLimits::default();
    let package =
        Package::open(&edited, &opc_limits, &XmlLimits::default()).expect("edited bytes must open");
    let edited_part_bytes = package
        .part(SLIDE_PART)
        .expect("part present")
        .bytes()
        .to_vec();
    let original_declaration = SLIDE_BULLET_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_BULLET_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn set_paragraph_bullet_reaches_a_shape_nested_inside_a_group() {
    let original = tiny_pkg_with_group_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 11); // NestedTarget, one p:grpSp deep, no a:pPr

    let edited = set_paragraph_bullet_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        ParagraphBulletEdit::Char { ch: '\u{2022}' },
    )
    .expect("must succeed against a shape nested inside a group");

    assert_eq!(
        resolve_nested_paragraph_props_via_engine(&edited, SLIDE_PART, shape_id, 0)
            .and_then(|p| p.bullet)
            .map(|b| b.kind),
        Some(BulletKind::Char("\u{2022}".to_string()))
    );
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// -------------------------------------------------------- hyperlink path

#[test]
fn set_hlink_click_inserts_fresh_when_none_before() {
    let mut props = bare_run_props(0);
    assert!(props.hlink_click.is_none());
    props.set_hlink_click("rId7".to_string());
    let h = props
        .hlink_click
        .expect("hlink_click must be Some after set_hlink_click");
    assert_eq!(h.r_id, "rId7");
    assert_eq!(
        h.at, props.at,
        "a freshly-inserted hlink reuses the rPr's own ChildRef as filler"
    );
}

#[test]
fn set_hlink_click_replaces_existing_preserving_its_captured_position() {
    let mut props = bare_run_props(0);
    let original_at = ChildRef {
        ordinal: 3,
        node: 99,
    };
    props.hlink_click = Some(HlinkClick {
        r_id: "rId1".to_string(),
        unknown_attrs: Vec::new(),
        at: original_at,
    });
    props.set_hlink_click("rId9".to_string());
    let h = props.hlink_click.expect("still Some");
    assert_eq!(h.r_id, "rId9");
    assert_eq!(
        h.at, original_at,
        "replacing an existing hlink must reuse its own captured ChildRef, not the rPr's"
    );
}

/// Slide 1: shape `cNvPr id="2"` ("Linked") has one run whose `a:rPr`
/// already carries a real, typeable `<a:hlinkClick r:id="rId2"/>`
/// (rId2 resolving, via this same fixture's own `SLIDE_HLINK_RELS`, to a
/// real `TargetMode="External"` hyperlink relationship) -- the
/// replace/remove path. Shape `cNvPr id="3"` ("Plain") has a bare,
/// self-closing `<a:rPr lang="en-US"/>` with no hyperlink at all -- the
/// fresh-insert path. Shape `cNvPr id="4"` ("ActionOnly") has an
/// `a:hlinkClick` with `@action` but deliberately NO `@r:id` at all -- a
/// real, legal ECMA `CT_Hyperlink` shape
/// [`xenon_model::lift::hlink_click_fields`]'s own trial does not type
/// (that function's own doc comment), exercising
/// `EditError::UnsupportedExistingHyperlink`. Shape `cNvPr id="5"`
/// ("NoProps") has a run with NO `a:rPr` element at all, exercising
/// `EditError::RunHasNoProperties` (the same shared guard every other
/// run-level primitive in this module already reuses).
const SLIDE_HLINK_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Linked"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" dirty="0"><a:hlinkClick r:id="rId2"/></a:rPr><a:t>Linked</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Plain"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>Plain</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="ActionOnly"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"><a:hlinkClick action="ppaction://hlinksldjump"/></a:rPr><a:t>ActionOnly</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="NoProps"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>NoProps</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#;

/// `rId1` an unrelated, pre-existing EXTERNAL relationship (deliberately
/// not an internal `slideLayout` reference: this fixture's own package
/// carries no real `ppt/slideLayouts/slideLayout1.xml` part, and an
/// internal reference to a part that does not actually exist would earn
/// its own `BrokenReference` diagnostic on every `Package::open` this
/// suite's own tests perform -- an External target is never resolved/
/// fetched at all, so it carries no such requirement), so pruning/minting
/// tests can tell "the unrelated row survived" apart from "the hyperlink
/// row survived"; `rId2` the real external hyperlink shape `cNvPr id="2"`'s
/// own `a:hlinkClick` already references.
const SLIDE_HLINK_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/unrelated" TargetMode="External"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/original" TargetMode="External"/>
</Relationships>"#;

const SLIDE_RELS_PART: &str = "/ppt/slides/_rels/slide1.xml.rels";

fn tiny_pkg_with_hyperlink_slide() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_HLINK_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_HLINK_RELS),
    ])
}

/// The multi-part generalization of [`assert_only_named_part_changed`],
/// needed since [`set_run_hyperlink_and_reserialize`] may touch up to TWO
/// parts in one call (the slide part, always; its own `.rels` part,
/// whenever a relationship was minted or pruned -- that primitive's own
/// doc comment). Works at the raw ZIP-member level directly (compressed
/// bytes/method/CRC32) rather than through `detect_losses`: that
/// detector's own `touched_part` is singular and additionally requires
/// the part to already exist on the BEFORE side
/// (`LossDetectError::PartNotFound`), which a freshly-created `.rels`
/// part (this primitive's own "no prior `.rels` file" case) would
/// violate -- a direct member comparison has no such restriction.
fn assert_only_named_parts_changed(before: &[u8], after: &[u8], changed_parts: &[&str]) {
    let opc_limits = OpcLimits::default();
    let before_inv = read_inventory(before, &opc_limits).expect("before package opens");
    let after_inv = read_inventory(after, &opc_limits).expect("after package opens");
    for entry in &before_inv.members {
        let Some(name) = entry.part_name() else {
            continue;
        };
        if changed_parts.contains(&name.as_str()) {
            continue;
        }
        let after_entry = after_inv
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(name.as_str()))
            .unwrap_or_else(|| panic!("part {name} present before must still be present after"));
        let before_raw =
            read_member_raw_bytes(before, entry, &opc_limits).expect("before member reads");
        let after_raw =
            read_member_raw_bytes(after, after_entry, &opc_limits).expect("after member reads");
        assert_eq!(
            before_raw.bytes, after_raw.bytes,
            "part {name} must be byte-identical (compressed bytes) but changed"
        );
        assert_eq!(
            entry.crc32, after_entry.crc32,
            "part {name}: CRC32 changed but this part is not in changed_parts"
        );
    }
}

#[test]
fn round_trip_hyperlink_insert_creates_rels_file_when_none_existed() {
    let original = tiny_pkg_with_slide(); // no ppt/slides/_rels/slide1.xml.rels at all
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3); // "TextBox 2", bare rPr

    let edited = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/fresh".to_string()),
    )
    .expect("insert against a part with no prior .rels file must succeed");

    let props = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    let h = props
        .hlink_click
        .expect("run must now have a typed hlink_click");
    assert_eq!(
        h.r_id, "rId1",
        "first-ever mint against an empty/absent .rels file is rId1"
    );

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let edge = package
        .rel_graph()
        .edge(SLIDE_PART, "rId1")
        .expect("rId1 must resolve in the freshly-created .rels file");
    assert_eq!(edge.mode, RelMode::External);
    assert_eq!(edge.target_raw, "https://example.com/fresh");
}

#[test]
fn round_trip_hyperlink_insert_appends_to_existing_rels_file_preserving_prior_rows() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3); // "Plain", bare rPr, no hlink yet

    let edited = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/plain".to_string()),
    )
    .expect("insert against a part with an existing, unrelated .rels file must succeed");

    let props = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    let h = props
        .hlink_click
        .expect("run must now have a typed hlink_click");
    assert_eq!(
        h.r_id, "rId3",
        "rId1/rId2 already taken -- fresh mint must be rId3"
    );

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let graph = package.rel_graph();
    assert_eq!(
        graph
            .edge(SLIDE_PART, "rId1")
            .map(|e| e.target_raw.as_str()),
        Some("https://example.com/unrelated"),
        "the pre-existing, unrelated relationship must survive untouched"
    );
    assert_eq!(
        graph
            .edge(SLIDE_PART, "rId2")
            .map(|e| e.target_raw.as_str()),
        Some("https://example.com/original"),
        "shape 2's own pre-existing hyperlink relationship must survive untouched"
    );
    let new_edge = graph.edge(SLIDE_PART, "rId3").expect("rId3 must resolve");
    assert_eq!(new_edge.mode, RelMode::External);
    assert_eq!(new_edge.target_raw, "https://example.com/plain");

    assert_only_named_parts_changed(&original, &edited, &[SLIDE_PART, SLIDE_RELS_PART]);
}

#[test]
fn round_trip_hyperlink_replace_mints_fresh_id_and_prunes_old_relationship() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // "Linked", already hlinkClick r:id=rId2

    let edited = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/replaced".to_string()),
    )
    .expect("replace must succeed");

    let props = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    let h = props
        .hlink_click
        .expect("run must still have a typed hlink_click");
    assert_eq!(
        h.r_id, "rId3",
        "replace always mints a fresh id, never reuses rId2"
    );

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let graph = package.rel_graph();
    assert!(
        graph.edge(SLIDE_PART, "rId2").is_none(),
        "the prior relationship rId2 pointed at must be pruned on replace"
    );
    assert_eq!(
        graph
            .edge(SLIDE_PART, "rId1")
            .map(|e| e.target_raw.as_str()),
        Some("https://example.com/unrelated"),
        "the unrelated relationship must survive untouched"
    );
    let new_edge = graph.edge(SLIDE_PART, "rId3").expect("rId3 must resolve");
    assert_eq!(new_edge.mode, RelMode::External);
    assert_eq!(new_edge.target_raw, "https://example.com/replaced");

    assert_only_named_parts_changed(&original, &edited, &[SLIDE_PART, SLIDE_RELS_PART]);
}

#[test]
fn round_trip_hyperlink_remove_clears_element_and_prunes_relationship() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2); // "Linked"

    let edited = set_run_hyperlink_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, None)
        .expect("remove must succeed");

    let props = resolve_run_props_via_engine(&edited, SLIDE_PART, shape_id, 0, 0);
    assert!(
        props.hlink_click.is_none(),
        "hlink_click must be None after removal"
    );

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let graph = package.rel_graph();
    assert!(
        graph.edge(SLIDE_PART, "rId2").is_none(),
        "the now-unreferenced relationship rId2 must be pruned"
    );
    assert_eq!(
        graph
            .edge(SLIDE_PART, "rId1")
            .map(|e| e.target_raw.as_str()),
        Some("https://example.com/unrelated"),
        "the unrelated relationship must survive untouched"
    );

    assert_only_named_parts_changed(&original, &edited, &[SLIDE_PART, SLIDE_RELS_PART]);
}

#[test]
fn round_trip_hyperlink_edit_preserves_the_parts_own_xml_declaration_byte_for_byte() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let edited = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/decl".to_string()),
    )
    .expect("must succeed");

    let package = Package::open(&edited, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must open");
    let edited_part_bytes = package
        .part(SLIDE_PART)
        .expect("part present")
        .bytes()
        .to_vec();
    let original_declaration = SLIDE_HLINK_XML
        .split(|&b| b == b'\n')
        .next()
        .expect("SLIDE_HLINK_XML's own first line is its declaration");
    assert!(
        edited_part_bytes.starts_with(original_declaration),
        "the edited part must start with the exact original XML declaration, byte for byte -- \
         got: {:?}",
        String::from_utf8_lossy(&edited_part_bytes[..edited_part_bytes.len().min(80)])
    );
}

#[test]
fn set_run_hyperlink_and_reserialize_rejects_empty_url() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let err = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some(String::new()),
    )
    .expect_err("an empty url must be rejected before writing anything");
    assert!(matches!(err, EditError::InvalidHyperlinkUrl { .. }));
}

#[test]
fn set_run_hyperlink_and_reserialize_rejects_illegal_control_char_in_url() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let err = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/\u{0}bad".to_string()),
    )
    .expect_err("a raw NUL byte must be rejected before writing anything");
    assert!(matches!(err, EditError::InvalidHyperlinkUrl { .. }));
}

#[test]
fn set_run_hyperlink_and_reserialize_remove_with_no_existing_hyperlink_is_named_error() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3); // "Plain", no hlink at all

    let err = set_run_hyperlink_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, None)
        .expect_err("removing a hyperlink that does not exist must be a named error");
    assert!(matches!(err, EditError::NoHyperlinkChangeRequested { .. }));
}

#[test]
fn set_run_hyperlink_and_reserialize_rejects_unsupported_existing_hyperlink_on_insert() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4); // "ActionOnly", hlinkClick w/ no @r:id

    let err = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/should-not-write".to_string()),
    )
    .expect_err("an action-only a:hlinkClick with no @r:id must not be silently duplicated");
    assert!(matches!(
        err,
        EditError::UnsupportedExistingHyperlink { .. }
    ));
}

#[test]
fn set_run_hyperlink_and_reserialize_rejects_unsupported_existing_hyperlink_on_remove_too() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 4); // "ActionOnly"

    let err = set_run_hyperlink_and_reserialize(&original, SLIDE_PART, shape_id, 0, 0, None)
        .expect_err(
            "removal must not silently report NoHyperlinkChangeRequested when an unsupported \
             a:hlinkClick genuinely is present",
        );
    assert!(matches!(
        err,
        EditError::UnsupportedExistingHyperlink { .. }
    ));
}

#[test]
fn set_run_hyperlink_and_reserialize_errors_on_run_with_no_rpr() {
    let original = tiny_pkg_with_hyperlink_slide();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 5); // "NoProps", a:r with no a:rPr at all

    let err = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/no-props".to_string()),
    )
    .expect_err("a run with no a:rPr at all is out of scope, same as every other run-style edit");
    assert!(matches!(err, EditError::RunHasNoProperties { .. }));
}

#[test]
fn set_run_hyperlink_and_reserialize_errors_on_unknown_shape_id() {
    let original = tiny_pkg_with_hyperlink_slide();
    let bogus_id = ObjectId::derive_shape(SLIDE_PART, 999);

    let err = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        bogus_id,
        0,
        0,
        Some("https://example.com/nope".to_string()),
    )
    .expect_err("an unknown shape id must be a clean error, not a panic");
    assert!(matches!(err, EditError::ShapeNotFound { .. }));
}

/// Regression: `mint_fresh_relationship_id` (private to `xenon_model::edit`,
/// exercised here only through this public entry point) must degrade
/// cleanly rather than panic (REL-REQ-5 -- "never panic on adversarial/
/// malformed input"), the identical discipline this module's own
/// `mint_next_slide_number`/`max_sldid`/`max_numeric_rid`'s own call site
/// already apply via `saturating_add` for the structurally identical
/// "mint the next N" computation one cluster over. Exercised against a
/// `.rels` file whose existing `Relationship@Id` is already `"rId" +
/// u64::MAX` -- an adversarially-crafted (never PowerPoint-authored) row,
/// but a legal `xsd:ID` token OPC does not forbid. Before this fix,
/// `max_seen + 1` overflowed and panicked ("attempt to add with overflow")
/// on any debug/overflow-checks build instead of returning a typed
/// `Result` -- confirmed via a throwaway repro against this exact public
/// entry point before the fix landed, not assumed.
#[test]
fn set_run_hyperlink_and_reserialize_does_not_panic_when_existing_rid_is_u64_max() {
    let rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  \
         <Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com/x\" TargetMode=\"External\"/>\n\
         </Relationships>",
        u64::MAX
    );
    let original = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_HLINK_XML),
        ("ppt/slides/_rels/slide1.xml.rels", rels.as_bytes()),
    ]);
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3); // "Plain", bare rPr, no hlink yet

    // The only bug under test is an unwinding panic; either a clean Ok or
    // a clean Err is an acceptable outcome for this pathological input.
    let _ = set_run_hyperlink_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        0,
        Some("https://example.com/plain".to_string()),
    );
}

/// **Regression: grouping a shape with no position of its own is refused,
/// rather than fabricating one.**
///
/// `TopSibling` (`cNvPr id="2"`) has an empty `<p:spPr/>`. Before this
/// guard, `group_shapes_and_reserialize` unioned `node_off_ext`'s `(0, 0)`
/// default into the group's box -- writing a made-up coordinate into the
/// document -- and produced a group `ungroup_shapes_and_reserialize` then
/// refused to dissolve (`UngroupChildHasNoXfrm`). Found by composing the
/// two ops in the viewer, not by reading either one.
#[test]
fn group_refuses_a_target_with_no_position_of_its_own() {
    let original = tiny_pkg_with_group_slide();
    let positionless = zid(2);
    let other_positionless = zid(20);

    let err = group_shapes_and_reserialize(&original, SLIDE_PART, &[positionless, other_positionless])
        .expect_err("a target with no a:xfrm must be refused");
    assert_eq!(
        err,
        EditError::GroupTargetHasNoXfrm {
            shape_id: positionless
        }
    );
}

/// **A structural problem is reported ahead of a missing position,
/// whatever order the caller listed the targets in.**
///
/// The two targets here have one problem each: `zid(2)` has no position,
/// `zid(11)` is nested inside another group. The nesting error wins in
/// BOTH orders, because it is the one that cannot be fixed within the
/// request. Asserting only one order would not distinguish "structure is
/// validated first" from "the first-listed target is validated first".
#[test]
fn a_nesting_error_outranks_a_missing_position_in_either_order() {
    let original = tiny_pkg_with_group_slide();
    let positionless = zid(2);
    let nested = zid(11);

    for order in [[positionless, nested], [nested, positionless]] {
        let err = group_shapes_and_reserialize(&original, SLIDE_PART, &order)
            .expect_err("this request has two problems");
        assert_eq!(
            err,
            EditError::GroupTargetNotTopLevel { shape_id: nested },
            "order {order:?} must report the nesting problem, not the position one"
        );
    }
}
