//! SPEC-15 coverage-grid evidence for the
//! `graphicframe-internals-tables-charts-smartart-diagrams-ole` row
//! (`tools/coverage-grid.json`): real, end-to-end proof that a
//! `p:graphicFrame` wrapping a real `a:tbl` (table) lifts with only its
//! `a:graphic/a:graphicData@uri` mined into a typed field
//! ([`xenon_model::tree::GraphicRef::uri`]) while the entire table --
//! grid, rows, cells, cell text, per-edge borders, table style id, and all
//! -- is preserved verbatim in [`xenon_model::tree::GraphicFrame::unknown`],
//! never decomposed into any typed table/row/cell model (xenon-model has
//! none). This is the concrete, real-file counterpart to
//! `GraphicFrame`'s/`GraphicRef`'s own doc comments (`crates/xenon-model/src/
//! tree.rs`) and to `build_graphic_frame` (`crates/xenon-model/src/lift.rs`),
//! run against `Test_Examples/pptx/lo_oox_table-shadow.pptx` rather than a
//! synthetic snippet, per this project's standing preference for real
//! end-to-end proof where practical.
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
/// on the other's test code, and the helper is a handful of lines).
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

const TABLE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

#[test]
fn real_world_table_lifts_with_only_uri_typed_and_full_tbl_preserved_verbatim() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_table-shadow.pptx") else {
        return;
    };
    let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("lo_oox_table-shadow.pptx opens as a package");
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

    let graphic_frames: Vec<_> = lifted
        .tree
        .shapes
        .iter()
        .filter_map(|n| match n {
            ShapeNode::GraphicFrame(gf) => Some(gf),
            _ => None,
        })
        .collect();
    assert_eq!(
        graphic_frames.len(),
        1,
        "this fixture's slide1.xml has exactly one p:graphicFrame (the table); got {} \
         GraphicFrame node(s) among {} total shapes -- diags: {diags:?}",
        graphic_frames.len(),
        lifted.tree.shapes.len()
    );
    let gf = graphic_frames[0];

    // The one thing that IS typed: the graphicData's own @uri, mined
    // verbatim -- this is the entirety of what xenon-model claims about
    // this table's content.
    let graphic_ref = gf
        .graphic_ref
        .as_ref()
        .expect("a:graphic/a:graphicData@uri is present and parseable on a real table frame");
    assert_eq!(
        graphic_ref.uri, TABLE_URI,
        "graphic_ref.uri must be mined verbatim from a:graphicData@uri"
    );

    // Everything else about the table -- the a:tbl element itself, with
    // its grid/rows/cells/borders/style-id -- must be sitting in the
    // frame's own UnknownBag, preserved verbatim, not silently dropped and
    // not decomposed into any typed field (there is no typed field it
    // could go into: GraphicFrame has none for table content).
    let bag_text: String = gf
        .unknown
        .entries()
        .iter()
        .map(|e| String::from_utf8_lossy(&e.bytes))
        .collect::<Vec<_>>()
        .join("");
    assert!(
        bag_text.contains("<a:tbl>") || bag_text.contains("<a:tbl "),
        "the frame's UnknownBag must contain the preserved <a:tbl> element verbatim; \
         bag content was: {bag_text:?}"
    );
    // Spot-check a few concrete pieces of the table's real content survive
    // byte-verbatim inside the bag -- not just "some bytes", but this
    // table's actual authored cell text, style id, and border markup,
    // proving the preservation is genuinely whole-subtree, not a
    // truncated or partially-summarized copy.
    for needle in [
        "<a:tbl>",
        "<a:tblGrid>",
        "<a:tc>",
        "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}", // this table's own tableStyleId
        "<a:t>A1</a:t>",                          // this table's own authored cell text
    ] {
        assert!(
            bag_text.contains(needle),
            "expected {needle:?} to survive verbatim in the preserved a:graphic bag; \
             bag content was: {bag_text:?}"
        );
    }
}
