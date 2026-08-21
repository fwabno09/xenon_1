//! SPEC-15 coverage-grid evidence for the `shape-effects-shadow-raw` row
//! (`tools/coverage-grid.json`): real, end-to-end proof that a real,
//! ordinary `p:sp` shape's `a:effectLst`/`a:outerShdw` (drop shadow) lifts
//! with zero typed representation at all -- [`xenon_model::tree::SpPr`] has
//! no shadow/effect field, so the entire subtree lands verbatim in
//! [`xenon_model::tree::SpPr::unknown`], attribute values and nesting order
//! intact, never decomposed or interpreted. This is the concrete, real-file
//! counterpart to `SpPr`'s own doc comment (`crates/xenon-model/src/
//! tree.rs`, which lists `a:effectLst` among its explicitly unmodeled
//! children), run against `Test_Examples/pptx/oxpt_PB001-Input2.pptx`
//! rather than a synthetic snippet, per this project's standing preference
//! for real end-to-end proof where practical -- and per this exact
//! precedent already set by `graphicframe_table_bag_preservation.rs` for a
//! different, also fixture-gapped, construct.
//!
//! `Test_Examples/` is an ad hoc, untracked, NOT-rights-cleared local corpus
//! (see `Test_Examples/README.md` and `crates/xenon-core/tests/render_e2e.rs`'s
//! own identical helper) -- this test degrades to a loud `SKIPPED:` no-op on
//! a fresh checkout / CI that doesn't have the folder populated, rather than
//! failing the suite.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_model::tree::ShapeNode;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Mirrors `crates/xenon-core/tests/render_e2e.rs`'s own
/// `test_examples_pptx_or_skip` helper exactly (same file, same reasoning;
/// duplicated rather than shared across crates since neither crate depends
/// on the other's test code, and the helper is a handful of lines) --
/// already duplicated once more this way by
/// `graphicframe_table_bag_preservation.rs` in this same crate.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = repo_root().join("Test_Examples").join("pptx").join(name);
    if !path.exists() {
        // `XENON_REQUIRE_TEST_EXAMPLES`, opt-in: turns a missing-corpus skip
        // into a hard failure instead of a silent pass -- see `render_e2e.rs`'s
        // own `test_examples_file_or_skip` for the full rationale.
        if std::env::var_os("XENON_REQUIRE_TEST_EXAMPLES").is_some() {
            panic!(
                "Test_Examples/pptx/{name} not present, but XENON_REQUIRE_TEST_EXAMPLES is set \
                 -- refusing to silently skip a real-fixture test (see \
                 Test_Examples/README.md; unset this env var on a machine that legitimately \
                 lacks the corpus)"
            );
        }
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// The exact, real, authored `a:effectLst` subtree on shape id 36 of
/// `oxpt_PB001-Input2.pptx`'s `ppt/slides/slide1.xml` -- attribute values
/// and nesting order both pinned in one contiguous string, so this test
/// proves genuine structure/order preservation (an implementation that
/// preserved the same bytes in a different order, or substituted a
/// different `blurRad`/`dist`/`dir`/`algn`/color/alpha value, would fail
/// this exact-substring check even though "some effectLst text" would still
/// be present somewhere in the bag).
const EXPECTED_EFFECT_LST_VERBATIM: &str = "<a:effectLst><a:outerShdw blurRad=\"190500\" dist=\"228600\" dir=\"2700000\" algn=\"ctr\"><a:srgbClr val=\"000000\"><a:alpha val=\"30000\"/></a:srgbClr></a:outerShdw></a:effectLst>";

#[test]
fn real_world_shape_shadow_lifts_with_zero_typed_fields_and_effectlst_preserved_verbatim() {
    let Some(bytes) = test_examples_pptx_or_skip("oxpt_PB001-Input2.pptx") else {
        return;
    };
    let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("oxpt_PB001-Input2.pptx opens as a package");
    let part_name = "/ppt/slides/slide1.xml";
    let part = package
        .part(part_name)
        .unwrap_or_else(|| panic!("{part_name} present in the package"));
    let tree = RawTree::parse(part.bytes(), &XmlLimits::default())
        .expect("slide1.xml parses as well-formed XML");
    let mut diags: Vec<Diagnostic> = Vec::new();
    let lifted = lift_part(&tree, part_name, &mut diags)
        .expect("no internal lift error")
        .expect("slide1.xml is shape-bearing (has p:cSld/p:spTree)");

    // Find the one real shape this fixture authors with cNvPr id=36
    // ("Text Placeholder 5") -- the shape that actually carries the
    // outerShdw in the real file, confirmed by direct decompression.
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.cnvpr_id == 36 => Some(s),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "expected a p:sp with cNvPr id=36 among {} total shapes; diags: {diags:?}",
                lifted.tree.shapes.len()
            )
        });
    assert_eq!(shape.name, "Text Placeholder 5");

    let sp_pr = shape
        .sp_pr
        .as_ref()
        .expect("shape 36 has a real, non-empty p:spPr in the source file");

    // The transform IS typed (this grid's own shape-transforms-xfrm row) --
    // sanity-check it lifted too, so this test is exercising the real
    // shape, not an empty stand-in.
    let xfrm = sp_pr
        .xfrm
        .as_ref()
        .expect("shape 36's p:spPr carries a real a:xfrm in the source file");
    let off = xfrm
        .off
        .as_ref()
        .expect("shape 36's a:xfrm carries a real a:off in the source file");
    assert_eq!(off.x, 396_875);
    assert_eq!(off.y, 1_160_871);

    // The effect (shadow) is NOT typed anywhere: no field on SpPr exists
    // for it at all -- the whole a:effectLst subtree must be sitting in
    // the shape's own UnknownBag, preserved verbatim, order and attribute
    // values intact, not decomposed and not silently dropped.
    let bag_text: String = sp_pr
        .unknown
        .entries()
        .iter()
        .map(|e| String::from_utf8_lossy(&e.bytes))
        .collect::<Vec<_>>()
        .join("");
    assert!(
        bag_text.contains(EXPECTED_EFFECT_LST_VERBATIM),
        "expected the exact, real, authored <a:effectLst>...<a:outerShdw>...</a:effectLst> \
         subtree (attribute values and nesting order intact) to survive verbatim in shape \
         36's own SpPr::unknown bag; bag content was: {bag_text:?}"
    );
}
