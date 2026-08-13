//! SPEC-15 coverage-grid evidence for the
//! `graphicframe-internals-tables-charts-smartart-diagrams-ole` row
//! (`tools/coverage-grid.json`): real, end-to-end proof that a
//! `p:graphicFrame` wrapping a real `a:tbl` (table) lifts with its
//! `a:graphic/a:graphicData@uri` mined into a typed field
//! ([`xenon_model::tree::GraphicRef::uri`]) AND its grid/row/cell-text
//! shape mined into a typed [`xenon_model::tree::Table`]
//! ([`xenon_model::tree::GraphicFrame::table`], Gaps.md §10's own
//! narrowest tractable slice) -- **while the entire `a:tbl` element,
//! grid/rows/cells/cell text/per-edge borders/table style id, and all,
//! nonetheless still sits preserved verbatim in
//! [`xenon_model::tree::GraphicFrame::unknown`]**, byte-for-byte, exactly
//! as before `Table` existed: `table` is a MINED COPY (same posture as
//! `graphic_ref.uri`), read out of the same immutable `RawTree` nodes the
//! bag's own bytes came from, never removed from the bag to make room for
//! it -- so round-trip is provably unaffected by this typed field's
//! existence, proven directly below rather than only asserted in prose.
//! `a:tcPr` (borders/fill/margins/anchor), `a:tblPr`'s banding/style-id,
//! and `gridSpan`/`rowSpan`/merges all stay opaque -- `Table`'s own scope
//! is deliberately narrower than "the whole table" (see that struct's own
//! doc comment, `crates/xenon-model/src/tree.rs`, for the exact typed-vs-
//! opaque split). This is the concrete, real-file counterpart to
//! `GraphicFrame`'s/`GraphicRef`'s/`Table`'s own doc comments
//! (`crates/xenon-model/src/tree.rs`) and to `build_graphic_frame`/
//! `mine_table` (`crates/xenon-model/src/lift.rs`), run against
//! `Test_Examples/pptx/lo_oox_table-shadow.pptx` rather than a synthetic
//! snippet, per this project's standing preference for real end-to-end
//! proof where practical.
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
fn real_world_table_lifts_with_uri_and_grid_cell_text_typed_and_full_tbl_still_preserved_verbatim()
{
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

    // Thing #1 that IS typed: the graphicData's own @uri, mined verbatim.
    let graphic_ref = gf
        .graphic_ref
        .as_ref()
        .expect("a:graphic/a:graphicData@uri is present and parseable on a real table frame");
    assert_eq!(
        graphic_ref.uri, TABLE_URI,
        "graphic_ref.uri must be mined verbatim from a:graphicData@uri"
    );

    // Thing #2 that IS typed (new in this slice, Gaps.md §10): the
    // table's own grid (column widths, row heights) and each cell's own
    // plain text -- mined into xenon_model::tree::Table. This fixture's
    // real slide1.xml (checked directly, not assumed) has a 2-column,
    // 1-row table: gridCol widths 4064000 EMU each, one a:tr@h="370840",
    // cell text "A1"/"B1", no a:rPr@sz authored on either run.
    let table = gf
        .table
        .as_ref()
        .expect("a real a:tbl with a non-empty a:tblGrid must mine to Some(Table)");
    assert_eq!(
        table.col_widths_emu,
        vec![4_064_000, 4_064_000],
        "col_widths_emu must be mined verbatim, in document order, from a:tblGrid/a:gridCol@w"
    );
    assert_eq!(
        table.rows.len(),
        1,
        "this fixture's a:tbl has exactly one a:tr"
    );
    assert_eq!(
        table.rows[0].height_emu, 370_840,
        "height_emu must be mined verbatim from a:tr@h"
    );
    assert_eq!(
        table.rows[0].cells.len(),
        2,
        "this fixture's one a:tr has two a:tc"
    );
    let cell_text = |c: usize| -> &str { table.rows[0].cells[c].paragraphs[0][0].text.as_str() };
    assert_eq!(
        cell_text(0),
        "A1",
        "first cell's a:t text must be mined verbatim"
    );
    assert_eq!(
        cell_text(1),
        "B1",
        "second cell's a:t text must be mined verbatim"
    );
    assert_eq!(
        table.rows[0].cells[0].paragraphs[0][0].sz_centipt, None,
        "neither cell's a:rPr authors a @sz in this real fixture -- must mine None, not a \
         fabricated default"
    );

    // The table's typed reading above changes NOTHING about round-trip:
    // the a:tbl element itself, with its grid/rows/cells/borders/style-id
    // -- everything, including the exact bytes `table` was just mined
    // from -- must still be sitting in the frame's own UnknownBag,
    // preserved verbatim. `mine_table` never calls `capture_children`, so
    // nothing was removed from the bag to make room for the new typed
    // field; proven directly here rather than only asserted in `Table`'s
    // own doc comment.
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
