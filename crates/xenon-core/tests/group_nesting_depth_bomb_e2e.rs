//! SPEC-14 A5 depth-bomb family, the "clip nesting" sub-case
//! (`appendix/appH.tex`'s own A5 row: "depth bombs: element/group/clip/
//! timing nesting", SEC-REQ-7's uniform 256-deep ceiling naming "clip
//! stacks (SPEC-05)" as one of the four bound structures) -- re-verified
//! against this checkout rather than trusted from an earlier report.
//!
//! **The finding, independently confirmed here:** clip-stack nesting has
//! no live code path in this workspace at all, so there is nothing left
//! to put a depth ceiling on. `xenon_raster::backend::TinySkiaBackend::
//! set_clip` is exactly `fn set_clip(&mut self, _active: bool) {}`
//! (`crates/xenon-raster/src/backend.rs`); `xenon_raster::scene::
//! SceneNode` has only `Group`/`Path` variants, no `Clip` kind exists to
//! even construct (`crates/xenon-raster/src/scene.rs`'s own top-of-file
//! doc comment and enum definition); and a workspace-wide grep for
//! `.set_clip(` outside that trait method's declaration and its one
//! `impl` returns zero call sites in `xenon-core`/`xenon-raster::render`.
//! `crates/xenon-raster/src/backend.rs`'s own new
//! `set_clip_is_a_true_no_op_pixel_identical_with_or_without_it_called`
//! test (added alongside this file) pins that absence as a runtime-
//! checked invariant. Inventing a named ceiling constant for a recursive
//! clip-region walk that never runs would be dead code (and this
//! project's own clippy policy denies dead code), not a security fix --
//! so this file adds none.
//!
//! **What this file closes instead:** the real, present sibling of "clip
//! nesting" in the same A5 row -- **group nesting** -- already has two
//! real ceilings (`xenon_xml::guard::XmlLimits::default().max_depth`,
//! SEC-REQ-2's 256, enforced on every XML parse; `xenon_model::lift::
//! MAX_GROUP_DEPTH`, SPEC-01 SS11's edge row, also 256, enforced again at
//! lift time as defense-in-depth for configurations that raise the XML
//! guard). Both were previously proven correct only at their own layer's
//! unit tests (`crates/xenon-xml/tests/hardening.rs`;
//! `crates/xenon-model/tests/lift_p0.rs`'s
//! `group_depth_bound_makes_deep_subtree_opaque`), never through the
//! real, public rasterization pipeline
//! (`xenon_core::render::render_slide_png`/`resolve_slide_scene` ->
//! `xenon_layout::scene::{walk, walk_with_chain}`'s own group recursion
//! -> `xenon_raster::render::render_scene_png`) that a hostile document
//! actually reaches -- the literal "unbounded recursion or resource use
//! during rasterization" App H's A5 abuse case describes, and the
//! closest live analog to what a real clip-stack ceiling would protect
//! once clip regions are ever modeled (nested groups are, today, exactly
//! the mechanism Gaps.md SS7 cites as carrying unimplemented "child-
//! clipping semantics"). The three tests below close that integration
//! gap: a normal shallow-nested document renders correctly and
//! unaffected; a document nesting past the ceiling under default limits
//! is rejected before any resolve/raster work begins; and a shape tree
//! that reaches the lift-layer ceiling exactly (a scenario only reachable
//! when the outer XML guard has been deliberately relaxed) still renders
//! correctly, bounded, through the real raster backend.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png, resolve_slide_scene, RenderSlideError};
use xenon_layout::scene::resolve_scene;
use xenon_model::diag::Diagnostic;
use xenon_model::lift::{lift_part, MAX_GROUP_DEPTH};
use xenon_opc::writer::{compress_member, write_zip};
use xenon_raster::render::render_scene_png;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every part `tools/fixture-src/00_smoke/minimal` provides except
/// `ppt/slides/slide1.xml`, the one part every test in this file
/// substitutes.
const OTHER_MEMBERS: &[&str] = &[
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slides/_rels/slide1.xml.rels",
    "ppt/theme/theme1.xml",
];

/// Build a minimal, otherwise-legitimate `.pptx` -- every part identical
/// to the checked-in `tools/fixture-src/00_smoke/minimal` sources except
/// `ppt/slides/slide1.xml`, replaced with `slide1_xml` (same real-
/// container-not-a-hand-rolled-byte-string technique
/// `crates/xenon-core/tests/pixel_cap_e2e.rs` already established for
/// this fixture).
fn build_pptx_with_slide1(slide1_xml: &[u8]) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        slide1_xml,
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// `levels` nested `<p:grpSp>` open tags, each carrying a real
/// `p:grpSpPr/a:xfrm` (`off`=(`off_x`,`off_y`), `ext`=`ext`x`ext`,
/// `chOff`=(0,0), `chExt`=`ext`x`ext` -- equal `ext`/`chExt` keeps the
/// child-coordinate-space scale factor exactly 1.0 at every level, so the
/// composed transform reaching a shape `n` levels deep is a plain,
/// hand-checkable `n * (off_x, off_y)` translation, no rounding), plus
/// the matching flat run of `levels` `</p:grpSp>` close tags. Distinct
/// `cNvPr@id` per level (`10 + k`) so DM-A1 identity stays clean (no
/// `duplicate-id` diagnostic noise in tests that inspect diagnostics).
fn nested_group_opens(levels: u32, off_x: i64, off_y: i64, ext: i64) -> Vec<String> {
    (0..levels)
        .map(|k| {
            format!(
                concat!(
                    "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{}\" name=\"G{}\"/>",
                    "<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
                    "<p:grpSpPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/>",
                    "<a:ext cx=\"{}\" cy=\"{}\"/><a:chOff x=\"0\" y=\"0\"/>",
                    "<a:chExt cx=\"{}\" cy=\"{}\"/></a:xfrm></p:grpSpPr>"
                ),
                k + 10,
                k,
                off_x,
                off_y,
                ext,
                ext,
                ext,
                ext
            )
        })
        .collect()
}

fn closes(levels: u32) -> String {
    "</p:grpSp>".repeat(levels as usize)
}

const SHAPE_XML: &str = concat!(
    "<p:sp><p:nvSpPr><p:cNvPr id=\"999\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
    "<p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"500000\" cy=\"500000\"/></a:xfrm>",
    "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:sp>"
);

/// Full real-container transitional-namespace slide envelope (matches
/// `tools/fixture-src/00_smoke/minimal/ppt/slides/slide1.xml` exactly,
/// `spTree` body substituted).
fn slide1_envelope(sp_tree_body: &str) -> Vec<u8> {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
            "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
            "<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/>",
            "<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld>",
            "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
        ),
        sp_tree_body
    )
    .into_bytes()
}

// ---------------------------------------------------------------------
// 1. Normal document, a couple of nested groups: completely unaffected.
// ---------------------------------------------------------------------

/// A shallow, entirely legitimate depth (3 nested groups, none of this
/// file's ceilings anywhere near triggered) must resolve and render
/// through the real public API exactly as authored -- proving the
/// ceiling machinery this file's other two tests exercise costs nothing
/// and changes nothing for an ordinary document.
#[test]
fn shallow_nested_groups_resolve_and_render_at_the_exact_authored_position() {
    const LEVELS: u32 = 3;
    const OFF_X: i64 = 100_000;
    const OFF_Y: i64 = 50_000;
    const EXT: i64 = 9_000_000;

    let opens = nested_group_opens(LEVELS, OFF_X, OFF_Y, EXT);
    let body = format!("{}{}{}", opens.concat(), SHAPE_XML, closes(LEVELS));
    let pptx = build_pptx_with_slide1(&slide1_envelope(&body));

    let resolved =
        resolve_slide_scene(&pptx, "/ppt/slides/slide1.xml").expect("shallow nesting resolves");
    assert_eq!(
        resolved.shapes.len(),
        1,
        "exactly the one authored p:sp, nested groups contribute no \
         resolved shapes of their own"
    );

    // Equal ext/chExt at every level keeps scale exactly 1.0, so the
    // composed transform reaching the shape is a plain sum of the three
    // levels' own (off_x, off_y) -- hand-checkable, no rounding.
    let (min_x, min_y, max_x, max_y) = resolved.shapes[0].device_aabb();
    assert_eq!(
        (min_x, min_y),
        (i64::from(LEVELS) * OFF_X, i64::from(LEVELS) * OFF_Y),
        "3 levels of identical (off_x, off_y) translation must compose additively"
    );
    assert_eq!((max_x - min_x, max_y - min_y), (500_000, 500_000));

    let png = render_slide_png(&pptx, "/ppt/slides/slide1.xml").expect("shallow nesting renders");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "must be a real PNG");
}

// ---------------------------------------------------------------------
// 2. Hostile document, nesting past the ceiling: rejected before any
//    resolve/raster work, under the real default configuration.
// ---------------------------------------------------------------------

/// 300 nested `p:grpSp` -- comfortably past both SEC-REQ-2's XML-guard
/// ceiling and `MAX_GROUP_DEPTH`, both 256 by default -- through the
/// exact same real, public, default-configured entry point
/// `xenon-cli`'s own `render` subcommand calls. Under default limits the
/// *outer* XML guard (`xenon_xml::guard`, SEC-REQ-2) is what actually
/// fires first, since a raw XML element nested past its own configured
/// `max_depth` is refused before `quick-xml` (and therefore lift/layout/
/// raster) ever runs at all -- the strongest possible bound: zero
/// resolve work, zero raster work, for the *whole* pipeline, not just
/// the group-specific ceiling. This is the real, present analog of "a
/// hostile document nesting clip regions/paths deeply enough to cause
/// unbounded recursion or resource use during rasterization" this file's
/// module doc comment describes: rasterization is never reached at all.
#[test]
fn deeply_nested_groups_are_rejected_before_any_rasterization_under_default_limits() {
    const LEVELS: u32 = 300;
    assert!(
        LEVELS > XmlLimits::default().max_depth,
        "fixture must actually exceed the default XML nesting ceiling"
    );

    let opens = nested_group_opens(LEVELS, 10_000, 10_000, 1_000_000);
    let body = format!("{}{}", opens.concat(), closes(LEVELS));
    let pptx = build_pptx_with_slide1(&slide1_envelope(&body));

    let err = render_slide_png(&pptx, "/ppt/slides/slide1.xml")
        .expect_err("300 levels of group nesting must not rasterize");
    let RenderSlideError::XmlParse(detail) = &err else {
        panic!("expected RenderSlideError::XmlParse (the SEC-REQ-2 guard front door), got {err:?}");
    };
    assert!(
        detail.contains("DepthCeiling"),
        "must fail specifically at the named SEC-REQ-2 depth ceiling, not some other XML \
         failure (a real unbounded-recursion crash/hang would mean the guard never ran): {detail}"
    );
}

// ---------------------------------------------------------------------
// 3. Shape tree that reaches the lift-layer ceiling exactly (only
//    reachable with a deliberately relaxed XML guard): still renders,
//    bounded, through the real raster backend.
// ---------------------------------------------------------------------

/// With the XML guard's own `max_depth` raised (simulating a
/// non-default profile, or simply proving defense-in-depth rather than
/// relying on the outer guard alone -- the same reason
/// `crates/xenon-model/tests/lift_p0.rs`'s own
/// `group_depth_bound_makes_deep_subtree_opaque` raises it), 300 nested
/// `p:grpSp` reach `xenon_model::lift`'s own independent `MAX_GROUP_DEPTH`
/// ceiling instead: groups 1..=256 lift as real, typed `ShapeNode::Group`
/// nodes; level 257 onward stays opaque bytes, one `InvalidStructure`
/// diagnostic, no partial recursion into it. This test's own point is
/// what happens *next*, never exercised by the lift-layer test alone: a
/// full 256-deep chain of real `Group` nodes is handed to
/// `xenon_layout::scene::resolve_scene`, whose own `walk` recurses once
/// per group with no depth counter of its own (see that function's
/// source -- it trusts the lift-stage bound completely), and the
/// resulting scene is handed to the real raster backend
/// (`xenon_raster::render::render_scene_png`). Both complete, bounded,
/// producing a valid PNG with exactly the one shape this fixture plants
/// at the boundary (a sibling child of the depth-255 group, itself
/// tested at depth 256 -- the last depth `shape_liftable` accepts) --
/// proving the *downstream* pipeline handles the ceiling's own boundary
/// correctly, not just that lift stops recursing.
#[test]
fn group_nesting_at_the_lift_ceiling_still_rasterizes_bounded_when_the_xml_guard_is_relaxed() {
    const LEVELS: u32 = 300;
    let boundary = (MAX_GROUP_DEPTH - 1) as usize; // 255: last group whose *children* are still depth 256

    let opens = nested_group_opens(LEVELS, 10_000, 10_000, 1_000_000);
    assert!(
        opens.len() > boundary,
        "fixture must nest past the lift-layer ceiling"
    );
    let body = format!(
        "{}{}{}{}",
        opens[..boundary].concat(),
        SHAPE_XML,
        opens[boundary..].concat(),
        closes(LEVELS)
    );

    // Raised guard (mirrors lift_p0.rs's own precedent): the *model's*
    // MAX_GROUP_DEPTH bound is what binds here, not the XML guard.
    let raised_limits = XmlLimits {
        max_depth: 2048,
        ..XmlLimits::default()
    };
    let xml = slide1_envelope(&body);
    let tree = RawTree::parse(&xml, &raised_limits)
        .unwrap_or_else(|e| panic!("raised-limits XML parse must succeed: {e:?}"));

    let mut diags = Vec::new();
    let lifted = lift_part(&tree, "/ppt/slides/slide1.xml", &mut diags)
        .expect("no internal lift error")
        .expect("slide is shape-bearing");
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidStructure { .. })),
        "the lift-layer MAX_GROUP_DEPTH ceiling must have triggered for this fixture"
    );

    // Default slide size (12192000x6858000 EMU, the same 16:9 default
    // tools/fixture-src/00_smoke/minimal's own presentation.xml declares)
    // -- this test bypasses Package/OPC entirely (no way to pass a raised
    // XmlLimits through the public pptx-bytes API), so there is no
    // presentation part to read it from.
    let resolved = resolve_scene(&lifted.tree, 12_192_000, 6_858_000);
    assert_eq!(
        resolved.shapes.len(),
        1,
        "the full 256-deep real-Group recursion must complete and resolve exactly the \
         one shape planted at the boundary -- neither hanging nor silently dropping it"
    );

    let png =
        render_scene_png(&resolved).expect("bounded pipeline renders through the real backend");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "must be a real PNG");
}
