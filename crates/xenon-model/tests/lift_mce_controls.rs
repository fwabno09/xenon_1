//! `p:cSld/p:controls` + ECMA-376 Part 3 (ISO/IEC 29500-3 §10) Markup
//! Compatibility branch selection — the lift half of the ActiveX/OLE
//! control fallback slice.
//!
//! **The real bug this pins.** `Test_Examples/pptx/
//! lo_sd_control_background_color.pptx` slide 1 and `lo_sd_activex_
//! picture.pptx` slide 1 both render as a completely blank slide, while
//! real PowerPoint paints 26 / 17 controls. Their slide XML (read
//! directly, not assumed) explains why: **both have an entirely empty
//! `p:spTree`** — 214 bytes, `p:nvGrpSpPr` + `p:grpSpPr` and nothing else
//! — and every control lives in `p:cSld/p:controls`, a *sibling* of
//! `p:spTree`, wrapped in `mc:AlternateContent`:
//!
//! ```xml
//! <mc:AlternateContent xmlns:mc="...markup-compatibility/2006">
//!   <mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v">
//!     <p:control spid="1137" name="CheckBox1" r:id="rId2" .../>
//!   </mc:Choice>
//!   <mc:Fallback>
//!     <p:control name="CheckBox1" r:id="rId2" ...>
//!       <p:pic>...<a:blip r:embed="rId29"/>...</p:pic>
//!     </p:control>
//!   </mc:Fallback>
//! </mc:AlternateContent>
//! ```
//!
//! This engine understands neither VML nor any other vendor namespace, so
//! the `Requires="v"` choice does not qualify and `mc:Fallback` — the
//! branch carrying an ordinary, fully-supported `p:pic` — is selected.
//!
//! **What this suite deliberately also pins:** that the selection is the
//! *real* MCE rule and not a hardcoded "always take Fallback". The
//! synthetic cases below include a `mc:Choice` requiring a namespace this
//! engine genuinely does understand (PresentationML), and assert the
//! **Choice** branch wins there.
//!
//! **And that byte preservation did not move.** `p:controls` is still an
//! unclaimed `p:cSld` child: its bytes round-trip verbatim through
//! `LiftedPart::csld_unknown`, and the control pictures live in the
//! separate, read-only `LiftedPart::controls` — never spliced into
//! `ShapeTree::shapes`, which the writer replays by typed ordinal.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{LiftedPart, Picture};
use xenon_opc::container::OpcLimits;
use xenon_xml::emit::{emit_children, RawTypedChild};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

// ---------------------------------------------------------------- helpers

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `Test_Examples/pptx/{name}` — the untracked, not-rights-cleared local
/// corpus (see `Test_Examples/README.md`). `None` (with a printed SKIP
/// line) on a machine that does not have it, exactly the posture
/// `xenon-core`'s own `test_examples_pptx_or_skip` established.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

fn parse(bytes: &[u8]) -> RawTree {
    RawTree::parse(bytes, &XmlLimits::default()).expect("test XML parses")
}

fn lift_ok(tree: &RawTree, part: &str, diags: &mut Vec<Diagnostic>) -> LiftedPart {
    lift_part(tree, part, diags)
        .expect("no internal error")
        .expect("part is shape-bearing")
}

/// Lift `ppt/slides/slide1.xml` out of a real `.pptx`'s bytes.
fn lift_slide1(pptx: &[u8]) -> (RawTree, LiftedPart, Vec<Diagnostic>) {
    let package =
        Package::open(pptx, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let part = package
        .part("/ppt/slides/slide1.xml")
        .expect("slide1 present");
    let tree = part.xml(&XmlLimits::default()).expect("slide1 parses");
    // The lift borrows the package's tree; re-parse the same bytes into an
    // owned tree so the caller can keep both past this frame.
    let owned = parse(tree.src());
    let mut diags = Vec::new();
    let lifted = lift_ok(&owned, "/ppt/slides/slide1.xml", &mut diags);
    (owned, lifted, diags)
}

/// The element's content region (between start and end tag) — what typed
/// children + bag must reproduce byte-for-byte (App K B.5).
fn content_region(tree: &RawTree, idx: usize) -> &[u8] {
    match &tree.node(idx).kind {
        RawKind::Element {
            start_tag,
            end_tag: Some(end),
            ..
        } => &tree.src()[start_tag.end..end.start],
        _ => &[],
    }
}

/// A minimal transitional-namespace slide with an explicit `p:controls`
/// list after its (possibly empty) `p:spTree` — the real
/// `CT_CommonSlideData` sequence `bg?, spTree, custDataLst?, controls?,
/// extLst?`.
fn slide_with_controls(sp_tree_children: &str, controls_children: &str) -> Vec<u8> {
    format!(
        concat!(
            "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
            "<p:cSld><p:spTree>{}</p:spTree><p:controls>{}</p:controls>",
            "</p:cSld></p:sld>"
        ),
        sp_tree_children, controls_children
    )
    .into_bytes()
}

/// One ordinary `p:pic` (the exact shape a real `mc:Fallback` control
/// carries), parameterized so different branches can be told apart by
/// their `cNvPr@id` / `r:embed`.
fn pic(cnvpr_id: u32, name: &str, embed: &str, x: i64, y: i64) -> String {
    format!(
        concat!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"{}\" name=\"{}\"/>",
            "<p:cNvPicPr/><p:nvPr/></p:nvPicPr>",
            "<p:blipFill><a:blip r:embed=\"{}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>",
            "<p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"1935024\" cy=\"517317\"/>",
            "</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
        ),
        cnvpr_id, name, embed, x, y
    )
}

fn only_control(lifted: &LiftedPart) -> &Picture {
    assert_eq!(
        lifted.controls.len(),
        1,
        "expected exactly one lifted control picture, got {}",
        lifted.controls.len()
    );
    &lifted.controls[0]
}

fn off_ext(p: &Picture) -> ((i64, i64), (i64, i64)) {
    let xfrm = p
        .sp_pr
        .as_ref()
        .expect("control picture has p:spPr")
        .xfrm
        .as_ref()
        .expect("control picture has a:xfrm");
    let off = xfrm.off_emu();
    let ext = xfrm.ext.as_ref().expect("a:ext authored");
    ((off.x, off.y), (ext.cx, ext.cy))
}

// ----------------------------------------------- real fixtures (the bug)

/// The headline: the 26 controls of the real fixture now lift, with the
/// real geometry, identity and image relationship its `mc:Fallback`
/// branches actually author. Before this slice `LiftedPart` had no
/// `controls` field at all and every one of these was invisible to the
/// engine.
#[test]
fn lo_sd_control_background_color_lifts_all_26_mce_fallback_control_pictures() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_control_background_color.pptx") else {
        return;
    };
    let (_tree, lifted, _diags) = lift_slide1(&bytes);

    // The whole point: the shape tree itself is genuinely empty in this
    // fixture, so nothing but the control lift can put these on screen.
    assert!(
        lifted.tree.shapes.is_empty(),
        "this fixture's p:spTree really is empty; if this ever fails the \
         fixture changed and the rest of this test is measuring something else"
    );
    assert_eq!(lifted.controls.len(), 26);

    // First control, transcribed from the fixture's own slide1.xml.
    let first = &lifted.controls[0];
    assert_eq!(first.cnvpr_id, 4);
    assert_eq!(first.name, "CheckBox1");
    assert_eq!(first.image_rel.as_deref(), Some("rId29"));
    assert_eq!(
        off_ext(first),
        ((1_033_464, 1_192_213), (1_935_024, 517_317))
    );

    // Second control, likewise — proves the walk is a real list traversal.
    let second = &lifted.controls[1];
    assert_eq!(second.cnvpr_id, 3);
    assert_eq!(second.name, "CheckBox2");
    assert_eq!(second.image_rel.as_deref(), Some("rId30"));
    assert_eq!(
        off_ext(second),
        ((1_033_464, 2_007_222), (1_935_026, 656_465))
    );

    // Identity follows the one derivation convention (SPEC-01 §5 / B.4),
    // off the fallback p:pic's own p:cNvPr@id — no special-casing.
    assert_eq!(
        first.id,
        ObjectId::derive_shape("/ppt/slides/slide1.xml", 4),
        "control pictures derive their ObjectId exactly like every other shape"
    );
    assert_eq!(
        second.id,
        ObjectId::derive_shape("/ppt/slides/slide1.xml", 3)
    );

    // Every control resolved a real embedded image relationship, and all
    // 26 ids are distinct.
    assert!(lifted.controls.iter().all(|c| c.image_rel.is_some()));
    let mut ids: Vec<ObjectId> = lifted.controls.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 26, "all 26 control ObjectIds are distinct");
}

/// The sibling fixture — same root cause, verified rather than assumed.
#[test]
fn lo_sd_activex_picture_lifts_all_17_mce_fallback_control_pictures() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_activex_picture.pptx") else {
        return;
    };
    let (_tree, lifted, _diags) = lift_slide1(&bytes);

    assert!(
        lifted.tree.shapes.is_empty(),
        "this fixture's p:spTree is empty too -- the identical root cause"
    );
    assert_eq!(lifted.controls.len(), 17);

    let first = &lifted.controls[0];
    assert_eq!(first.cnvpr_id, 8);
    assert_eq!(first.name, "CommandButton1");
    assert_eq!(first.image_rel.as_deref(), Some("rId20"));
    assert_eq!(off_ext(first), ((516_766, 463_895), (1_828_869, 1_086_609)));
    assert_eq!(
        first.id,
        ObjectId::derive_shape("/ppt/slides/slide1.xml", 8)
    );
}

/// The preservation half, on the real fixture: lifting `p:controls`
/// changed **nothing** about the bytes. `p:cSld`'s content region is
/// still reproduced exactly by its typed children (`p:bg`?/`p:spTree`)
/// merged with `csld_unknown` — which still holds the whole `p:controls`
/// subtree verbatim, all 26 `mc:AlternateContent` elements of it.
#[test]
fn lifting_controls_leaves_the_csld_capture_emit_identity_byte_exact() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_control_background_color.pptx") else {
        return;
    };
    let (tree, lifted, _diags) = lift_slide1(&bytes);
    assert_eq!(lifted.controls.len(), 26, "precondition: controls did lift");

    let mut typed: Vec<RawTypedChild> = Vec::new();
    if let Some(bg) = lifted.bg {
        typed.push(RawTypedChild {
            ordinal: Some(bg.ordinal),
            bytes: tree.bytes(tree.node(bg.node).span).to_vec(),
        });
    }
    typed.push(RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: tree.bytes(tree.node(lifted.tree.at.node).span).to_vec(),
    });
    let mut rebuilt = Vec::new();
    emit_children(&mut rebuilt, &typed, &lifted.csld_unknown);
    assert_eq!(
        rebuilt.as_slice(),
        content_region(&tree, lifted.csld.node),
        "p:cSld's content region must still round-trip byte-for-byte"
    );

    // And the bag really is where p:controls lives -- not silently dropped
    // now that the pictures are mined out of it.
    let needle = b"<p:controls>";
    assert!(
        lifted
            .csld_unknown
            .entries()
            .iter()
            .any(|e| e.bytes.windows(needle.len()).any(|w| w == needle)),
        "the p:controls element must still be preserved verbatim in csld_unknown"
    );
}

// ---------------------------------------- MCE branch selection (the rule)

/// The real-world shape: a VML `mc:Choice` this engine does not
/// understand, so `mc:Fallback` is selected and its picture lifts.
#[test]
fn mce_selects_fallback_when_the_choice_requires_a_namespace_we_do_not_understand() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"v\">",
                "<p:control spid=\"1137\" name=\"CheckBox1\" r:id=\"rId2\">{}</p:control>",
                "</mc:Choice>",
                "<mc:Fallback><p:control name=\"CheckBox1\" r:id=\"rId2\">{}</p:control>",
                "</mc:Fallback></mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 1, 1),
            pic(22, "FromFallback", "rIdFallback", 1_033_464, 1_192_213),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);

    let control = only_control(&lifted);
    assert_eq!(control.cnvpr_id, 22, "the mc:Fallback branch must win");
    assert_eq!(control.name, "FromFallback");
    assert_eq!(control.image_rel.as_deref(), Some("rIdFallback"));
    assert_eq!(
        off_ext(control),
        ((1_033_464, 1_192_213), (1_935_024, 517_317))
    );
}

/// The pin that proves this is the **real ECMA-376 Part 3 rule** and not a
/// hardcoded "always take Fallback": when the `mc:Choice` requires a
/// namespace this engine genuinely does understand (PresentationML), the
/// **Choice** branch is selected and the Fallback is ignored.
#[test]
fn mce_selects_the_choice_when_its_required_namespace_is_understood() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice Requires=\"p\">",
                "<p:control name=\"C\" r:id=\"rId2\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\" r:id=\"rId2\">{}</p:control>",
                "</mc:Fallback></mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
            pic(22, "FromFallback", "rIdFallback", 9, 9),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);

    let control = only_control(&lifted);
    assert_eq!(
        control.cnvpr_id, 11,
        "a Choice whose Requires resolves to an understood namespace must win"
    );
    assert_eq!(control.image_rel.as_deref(), Some("rIdChoice"));
}

/// `@Requires` is a **list**: every prefix must be understood. Two
/// understood prefixes (DrawingML + PresentationML) still select the
/// Choice.
#[test]
fn mce_selects_the_choice_when_every_required_prefix_is_understood() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice Requires=\"a p\">",
                "<p:control name=\"C\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\">{}</p:control></mc:Fallback>",
                "</mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
            pic(22, "FromFallback", "rIdFallback", 9, 9),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert_eq!(only_control(&lifted).cnvpr_id, 11);
}

/// …and one un-understood prefix in the list disqualifies the whole
/// Choice, even when the rest are fine.
#[test]
fn mce_rejects_a_choice_when_any_one_required_prefix_is_not_understood() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"p v\">",
                "<p:control name=\"C\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\">{}</p:control></mc:Fallback>",
                "</mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
            pic(22, "FromFallback", "rIdFallback", 9, 9),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert_eq!(only_control(&lifted).cnvpr_id, 22);
}

/// The **first** qualifying `mc:Choice` in document order wins, not the
/// last and not the "best".
#[test]
fn mce_selects_the_first_qualifying_choice_in_document_order() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"v\">",
                "<p:control name=\"vml\">{}</p:control></mc:Choice>",
                "<mc:Choice Requires=\"p\">",
                "<p:control name=\"first-ok\">{}</p:control></mc:Choice>",
                "<mc:Choice Requires=\"a\">",
                "<p:control name=\"second-ok\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\">{}</p:control></mc:Fallback>",
                "</mc:AlternateContent>"
            ),
            pic(1, "Vml", "rIdVml", 1, 1),
            pic(2, "FirstOk", "rIdFirstOk", 2, 2),
            pic(3, "SecondOk", "rIdSecondOk", 3, 3),
            pic(4, "Fallback", "rIdFallback", 4, 4),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert_eq!(only_control(&lifted).cnvpr_id, 2);
}

/// An unbound `@Requires` prefix cannot be shown to be understood, so the
/// Choice is skipped (prefixes are resolved through the real in-scope
/// `xmlns` bindings, never trusted as spellings).
#[test]
fn mce_rejects_a_choice_whose_required_prefix_is_unbound() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice Requires=\"nosuchprefix\">",
                "<p:control name=\"C\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\">{}</p:control></mc:Fallback>",
                "</mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
            pic(22, "FromFallback", "rIdFallback", 9, 9),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert_eq!(only_control(&lifted).cnvpr_id, 22);
}

/// A `mc:Choice` with no `@Requires` at all (ECMA marks it required)
/// cannot state its requirements, so it cannot meet them.
#[test]
fn mce_rejects_a_choice_with_no_requires_attribute() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice><p:control name=\"C\">{}</p:control></mc:Choice>",
                "<mc:Fallback><p:control name=\"F\">{}</p:control></mc:Fallback>",
                "</mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
            pic(22, "FromFallback", "rIdFallback", 9, 9),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert_eq!(only_control(&lifted).cnvpr_id, 22);
}

// -------------------------------------------------- degradation (REL-REQ-5)

/// No qualifying `mc:Choice` and no `mc:Fallback` at all: nothing lifts,
/// nothing is fabricated, nothing panics.
#[test]
fn mce_with_no_qualifying_choice_and_no_fallback_lifts_nothing() {
    let xml = slide_with_controls(
        "",
        &format!(
            concat!(
                "<mc:AlternateContent ",
                "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
                "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"v\">",
                "<p:control name=\"C\">{}</p:control></mc:Choice>",
                "</mc:AlternateContent>"
            ),
            pic(11, "FromChoice", "rIdChoice", 7, 7),
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert!(lifted.controls.is_empty());
    assert!(lifted.tree.shapes.is_empty());
}

/// A `p:control` with no `p:pic` child — the ordinary shape of the
/// `mc:Choice` branch, and of a control with no fallback image at all —
/// paints nothing. REL-REQ-5: never fabricate a placeholder box, and in
/// particular never synthesize geometry out of the control's own
/// `@imgW`/`@imgH` (those are the ActiveX image's natural size, not a
/// layout rect).
#[test]
fn a_control_without_a_pic_child_lifts_nothing_and_fabricates_nothing() {
    let xml = slide_with_controls(
        "",
        concat!(
            "<mc:AlternateContent ",
            "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
            "<mc:Fallback>",
            "<p:control name=\"CheckBox1\" r:id=\"rId2\" imgW=\"1933560\" imgH=\"514440\"/>",
            "</mc:Fallback></mc:AlternateContent>"
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert!(lifted.controls.is_empty());
    assert!(
        !diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidStructure { .. })),
        "a control with no fallback picture is a normal MCE outcome, not an anomaly: {diags:?}"
    );
}

/// An empty `p:controls` element, and a slide with none at all, both lift
/// to an empty control list without incident.
#[test]
fn an_empty_or_absent_controls_list_lifts_to_no_controls() {
    let tree = parse(&slide_with_controls("", ""));
    let mut diags = Vec::new();
    assert!(lift_ok(&tree, "/p.xml", &mut diags).controls.is_empty());

    let no_controls = concat!(
        "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
        "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
        "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
        "<p:cSld><p:spTree/></p:cSld></p:sld>"
    );
    let tree = parse(no_controls.as_bytes());
    let mut diags = Vec::new();
    assert!(lift_ok(&tree, "/p.xml", &mut diags).controls.is_empty());
}

/// A bare `p:control` child, with no `mc:AlternateContent` wrapper at all
/// — `CT_ControlList`'s own schema child. The MCE wrapper is a producer
/// convention, not a requirement.
#[test]
fn a_bare_control_without_an_mce_wrapper_still_lifts_its_picture() {
    let xml = slide_with_controls(
        "",
        &format!(
            "<p:control name=\"Bare\" r:id=\"rId2\">{}</p:control>",
            pic(42, "BarePic", "rIdBare", 100, 200)
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    let control = only_control(&lifted);
    assert_eq!(control.cnvpr_id, 42);
    assert_eq!(control.image_rel.as_deref(), Some("rIdBare"));
    assert_eq!(off_ext(control), ((100, 200), (1_935_024, 517_317)));
}

// --------------------------------------------------------------- identity

/// DM-A1 allocates ids "in document order of the `cNvPr` elements", and
/// `p:controls` sits *after* `p:spTree` — so a `p:spTree` shape claims a
/// colliding `cNvPr@id` first and the control takes the `:dup` suffix,
/// never the other way round.
#[test]
fn control_ids_allocate_after_the_shape_trees_own_in_document_order() {
    let xml = slide_with_controls(
        &pic(7, "InSpTree", "rIdTree", 0, 0),
        &format!(
            "<p:control name=\"Dup\">{}</p:control>",
            pic(7, "InControls", "rIdControl", 5, 5)
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);

    assert_eq!(lifted.tree.shapes.len(), 1);
    assert_eq!(lifted.controls.len(), 1);
    assert_eq!(
        lifted.tree.shapes[0].id(),
        ObjectId::derive_shape("/ppt/slides/slide1.xml", 7),
        "the p:spTree shape, being first in document order, keeps the plain key"
    );
    assert_eq!(
        lifted.controls[0].id,
        ObjectId::derive_shape_dup("/ppt/slides/slide1.xml", 7, 1),
        "the control, lifted second, takes the :dup suffix"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::DuplicateId { cnvpr_id: 7, .. })),
        "the collision is diagnosed exactly as any other duplicate id: {diags:?}"
    );
}

/// A control `p:pic` with no parseable `p:cNvPr@id` cannot be given an
/// identity, so it stays unmodeled — with the same `invalid-value`
/// diagnostic a `p:spTree` candidate would earn.
#[test]
fn a_control_pic_without_a_parseable_cnvpr_id_stays_unmodeled_and_is_diagnosed() {
    let xml = slide_with_controls(
        "",
        concat!(
            "<p:control name=\"NoId\"><p:pic><p:nvPicPr>",
            "<p:cNvPr name=\"NoIdHere\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>",
            "<p:blipFill><a:blip r:embed=\"rId9\"/></p:blipFill>",
            "<p:spPr/></p:pic></p:control>"
        ),
    );
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
    assert!(lifted.controls.is_empty());
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidValue { .. })),
        "expected the shared cNvPr@id trial diagnostic: {diags:?}"
    );
}
