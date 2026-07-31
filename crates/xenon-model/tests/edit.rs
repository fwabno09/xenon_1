//! Unit + synthetic round-trip tests for the engine's first-ever
//! "mutate a value, then re-save a valid .pptx" primitive:
//! `xenon_model::tree::RunProps::set_solid_fill_rgb` (the setter, in
//! isolation) and `xenon_model::edit::set_run_color_and_reserialize` (the
//! standalone first-slice orchestrator — see that module's own doc
//! comment for its explicit, narrow scope statement).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::set_run_color_and_reserialize;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{ChildRef, ColorSpec, ColorValue, RunProps, ShapeNode, UnknownBag};
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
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
