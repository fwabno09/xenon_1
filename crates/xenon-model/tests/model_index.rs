//! `ModelIndex` suite (SPEC-01 §5.1 DM-A1 step 5 "Register (id -> arena
//! slot) in `ModelIndex`"; DM-REQ-20(c) "O(1) id -> object lookup", §13).
//!
//! Scope note (see `xenon_model::index`'s own doc comment for the full
//! honest accounting): this covers both the id -> [`ShapeNode`] half and,
//! as of this file's own newest tests, the paragraph/run identity half —
//! neither is stored anywhere on [`xenon_model::tree::Paragraph`]/
//! [`xenon_model::tree::Run`] themselves; `ModelIndex::build` recomputes
//! both from the owning shape's id plus document-order position instead.
//! DM-REQ-20(a)/(b) (reserve-by-estimate, per-slide materialize/release)
//! remain out of scope here — both need genuine arena-backed storage
//! this crate does not have yet.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::index::ModelIndex;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{LiftedPart, ShapeNode};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ---------------------------------------------------------------- helpers
// (mirrors crates/xenon-model/tests/lift_p0.rs's own small fixture
// helpers; kept independent rather than shared across test binaries,
// same posture every other test file here already takes)

fn corpus_deck(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).expect("corpus deck exists")
}

fn open(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("deck opens")
}

fn parse(bytes: &[u8]) -> RawTree {
    RawTree::parse(bytes, &XmlLimits::default()).expect("test XML parses")
}

fn slide_xml(sp_tree_children: &str) -> Vec<u8> {
    format!(
        concat!(
            "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
            "<p:cSld><p:spTree>{}</p:spTree></p:cSld></p:sld>"
        ),
        sp_tree_children
    )
    .into_bytes()
}

fn lift_ok(tree: &RawTree, part: &str, diags: &mut Vec<Diagnostic>) -> LiftedPart {
    lift_part(tree, part, diags)
        .expect("no internal error")
        .expect("part is shape-bearing")
}

/// Independent second counting method for the corpus-file test below: a
/// plain recursive walk (deliberately not reusing `ModelIndex` itself),
/// the same shape as `lift_p0.rs`'s own `collect_ids`.
fn collect_ids(shapes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for s in shapes {
        out.push(s.id());
        if let ShapeNode::Group(g) = s {
            collect_ids(&g.children, out);
        }
    }
}

/// Independent second counting method for paragraph/run ids: a plain
/// recursive walk over the typed tree that recomputes each id straight
/// from `ObjectId::paragraph_id`/`run_id` — deliberately not reusing
/// `xenon_model::index::walk` (a private function anyway) or any helper
/// `ModelIndex::build` itself calls, so this is a genuinely separate
/// derivation, not the same code path re-run.
fn collect_para_and_run_ids(
    shapes: &[ShapeNode],
    paras: &mut Vec<ObjectId>,
    runs: &mut Vec<ObjectId>,
) {
    for s in shapes {
        match s {
            ShapeNode::Shape(shape) | ShapeNode::Connector(shape) => {
                if let Some(body) = &shape.body {
                    for (p, para) in body.paragraphs.iter().enumerate() {
                        let p = u32::try_from(p).expect("test fixtures stay well under u32::MAX");
                        paras.push(shape.id.paragraph_id(p));
                        for r in 0..para.runs.len() {
                            let r =
                                u32::try_from(r).expect("test fixtures stay well under u32::MAX");
                            runs.push(shape.id.run_id(p, r));
                        }
                    }
                }
            }
            ShapeNode::Group(g) => collect_para_and_run_ids(&g.children, paras, runs),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

// ------------------------------------------------------------------ tests

#[test]
fn resolves_every_top_level_shape_by_its_derived_id() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"A\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"B\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>",
        "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"C\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId1\"/></p:blipFill><p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 3);

    let idx = ModelIndex::build(&lp);
    assert_eq!(idx.len(), 3);
    assert!(!idx.is_empty());

    for shape in &lp.tree.shapes {
        let found = idx.get(shape.id()).expect("every top-level shape indexed");
        assert_eq!(found, shape, "index must resolve to the exact same node");
    }
}

#[test]
fn resolves_nested_group_children_too() {
    // Same nested-group fixture shape as lift_p0.rs's own
    // `group_child_space_and_nested_ids` (one group, one shape nested one
    // level inside it) -- the case DM-A1's "walk in document order"
    // wording needs to reach past top-level shapes for.
    let xml = slide_xml(concat!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"10\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/>",
        "</p:nvGrpSpPr><p:grpSpPr/>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"11\" name=\"Inner\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>",
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"12\" name=\"Nested\"/><p:cNvGrpSpPr/><p:nvPr/>",
        "</p:nvGrpSpPr><p:grpSpPr/>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"13\" name=\"Deep\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp></p:grpSp>",
        "</p:grpSp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 1, "one top-level group");

    let idx = ModelIndex::build(&lp);
    // outer group + inner sp + nested group + deep sp = 4 registered
    // objects, even though only 1 is top-level.
    assert_eq!(idx.len(), 4);

    let outer_id = ObjectId::derive_shape("/ppt/slides/slideX.xml", 10);
    let inner_id = ObjectId::derive_shape("/ppt/slides/slideX.xml", 11);
    let nested_grp_id = ObjectId::derive_shape("/ppt/slides/slideX.xml", 12);
    let deep_id = ObjectId::derive_shape("/ppt/slides/slideX.xml", 13);

    assert!(matches!(idx.get(outer_id), Some(ShapeNode::Group(_))));
    assert!(matches!(idx.get(inner_id), Some(ShapeNode::Shape(_))));
    assert!(matches!(idx.get(nested_grp_id), Some(ShapeNode::Group(_))));
    assert!(matches!(idx.get(deep_id), Some(ShapeNode::Shape(_))));

    match idx.get(deep_id).unwrap() {
        ShapeNode::Shape(s) => assert_eq!(s.name, "Deep"),
        other => panic!("expected the deeply nested shape, got {other:?}"),
    }
}

#[test]
fn unregistered_id_resolves_to_none() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"1\" name=\"Only\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let idx = ModelIndex::build(&lp);
    let some_other_id = ObjectId::derive_shape("/ppt/slides/slideX.xml", 999);
    assert!(idx.get(some_other_id).is_none());
    assert!(!idx.contains(some_other_id));
    assert!(idx.contains(lp.tree.shapes[0].id()));
}

#[test]
fn empty_shape_tree_yields_an_empty_index() {
    let xml = slide_xml("");
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 0);

    let idx = ModelIndex::build(&lp);
    assert_eq!(idx.len(), 0);
    assert!(idx.is_empty());
}

/// Paragraph/run identities: a shape with two paragraphs, the first with
/// one run and the second with two, resolved through
/// `ModelIndex::get_paragraph`/`get_run` at the exact ids
/// `ObjectId::paragraph_id`/`run_id` derive from the owning shape's own
/// id -- the DM-REQ-20(c) half this run's own slice adds.
#[test]
fn resolves_paragraphs_and_runs_by_derived_id() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"Text\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/>",
        "</p:nvSpPr><p:spPr/>",
        "<p:txBody><a:bodyPr/><a:lstStyle/>",
        "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>First</a:t></a:r></a:p>",
        "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>Second</a:t></a:r>",
        "<a:r><a:rPr lang=\"en-US\"/><a:t>Third</a:t></a:r></a:p>",
        "</p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let shape_id = lp.tree.shapes[0].id();
    let idx = ModelIndex::build(&lp);

    // Shape count is unaffected by paragraphs/runs (`len()` stays
    // shape-only, see `ModelIndex::len`'s own doc comment).
    assert_eq!(idx.len(), 1);
    assert_eq!(idx.paragraph_len(), 2);
    assert_eq!(idx.run_len(), 3);

    let p0 = shape_id.paragraph_id(0);
    let p1 = shape_id.paragraph_id(1);
    assert!(idx.contains_paragraph(p0));
    assert!(idx.contains_paragraph(p1));
    assert_eq!(idx.get_paragraph(p0).unwrap().runs.len(), 1);
    assert_eq!(idx.get_paragraph(p1).unwrap().runs.len(), 2);

    let r_first = idx.get_run(shape_id.run_id(0, 0)).unwrap();
    assert_eq!(r_first.text, "First");
    let r_second = idx.get_run(shape_id.run_id(1, 0)).unwrap();
    assert_eq!(r_second.text, "Second");
    let r_third = idx.get_run(shape_id.run_id(1, 1)).unwrap();
    assert_eq!(r_third.text, "Third");

    // A run id from the wrong paragraph slot must not resolve.
    assert!(idx.get_run(shape_id.run_id(0, 1)).is_none());
    assert!(!idx.contains_run(shape_id.run_id(0, 1)));
}

/// Edge case a real corpus fixture actually authors
/// (`one-title.pptx`'s own slide layout body placeholder, see
/// `docs/PROGRESS.md`'s note on this test): a paragraph that has
/// `a:endParaRPr` but zero `a:r`/`a:br`/`a:fld` runs must still be
/// registered by paragraph id, with `run_len()` counting nothing for it.
#[test]
fn paragraph_with_zero_runs_is_still_indexed() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"Text\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/>",
        "<p:txBody><a:bodyPr/><a:lstStyle/>",
        "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>",
        "</p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let shape_id = lp.tree.shapes[0].id();
    let idx = ModelIndex::build(&lp);

    assert_eq!(idx.paragraph_len(), 1);
    assert_eq!(idx.run_len(), 0);
    let para = idx
        .get_paragraph(shape_id.paragraph_id(0))
        .expect("the zero-run paragraph is still registered");
    assert!(para.runs.is_empty());
}

/// A shape with no `p:txBody` at all contributes zero paragraphs/runs
/// (the common case: most shapes in these fixtures have no text).
#[test]
fn shape_with_no_text_body_contributes_no_paragraphs_or_runs() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"1\" name=\"NoText\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let idx = ModelIndex::build(&lp);
    assert_eq!(idx.len(), 1);
    assert_eq!(idx.paragraph_len(), 0);
    assert_eq!(idx.run_len(), 0);
}

/// Real-found-file proof, cross-checked by two independent counting
/// methods (the loop's own standing statistic-verification rule): every
/// 00_smoke shape-bearing part's `ModelIndex` size must match a plain
/// from-scratch recursive walk over the same tree, and every id from
/// that walk must resolve back through the index to a node with an
/// identical id. Also cross-checks paragraph/run ids the identical way,
/// via `collect_para_and_run_ids` (a from-scratch recursive walk sharing
/// no code with `ModelIndex::build`'s own private `walk`, same "two
/// independent methods" posture the shape half above already uses).
#[test]
fn model_index_matches_independent_walk_on_every_00_smoke_part() {
    let mut parts_checked = 0usize;
    let mut total_paragraphs = 0usize;
    let mut total_runs = 0usize;
    for deck in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let pkg = open(&corpus_deck(deck));
        for part in pkg.parts() {
            let Ok(tree) = part.xml(&XmlLimits::default()) else {
                continue;
            };
            let mut diags = Vec::new();
            let lifted = lift_part(tree, part.name(), &mut diags).expect("no internal error");
            let Some(lp) = lifted else { continue };
            parts_checked += 1;

            // Method 1: ModelIndex.
            let idx = ModelIndex::build(&lp);

            // Method 2: independent recursive walk (not sharing any code
            // with ModelIndex::build beyond the `ShapeNode::Group` match
            // every consumer of this tree already has to write).
            let mut walked = Vec::new();
            collect_ids(&lp.tree.shapes, &mut walked);

            assert_eq!(
                idx.len(),
                walked.len(),
                "{deck} {}: ModelIndex size disagrees with the independent walk",
                part.name()
            );
            for id in &walked {
                let found = idx.get(*id);
                assert!(
                    found.is_some(),
                    "{deck} {}: id from the independent walk missing from the index",
                    part.name()
                );
                assert_eq!(found.unwrap().id(), *id);
            }

            // Paragraph/run half, same two-method shape.
            let mut walked_paras = Vec::new();
            let mut walked_runs = Vec::new();
            collect_para_and_run_ids(&lp.tree.shapes, &mut walked_paras, &mut walked_runs);
            total_paragraphs += walked_paras.len();
            total_runs += walked_runs.len();

            assert_eq!(
                idx.paragraph_len(),
                walked_paras.len(),
                "{deck} {}: ModelIndex paragraph count disagrees with the independent walk",
                part.name()
            );
            assert_eq!(
                idx.run_len(),
                walked_runs.len(),
                "{deck} {}: ModelIndex run count disagrees with the independent walk",
                part.name()
            );
            for id in &walked_paras {
                assert!(
                    idx.get_paragraph(*id).is_some(),
                    "{deck} {}: paragraph id from the independent walk missing from the index",
                    part.name()
                );
            }
            for id in &walked_runs {
                assert!(
                    idx.get_run(*id).is_some(),
                    "{deck} {}: run id from the independent walk missing from the index",
                    part.name()
                );
            }
        }
    }
    assert_eq!(
        parts_checked, 14,
        "expected all 14 shape-bearing smoke parts checked"
    );
    // Guards against a vacuously-passing check, pinned to the exact counts
    // a direct inspection of `tools/fixture-src/00_smoke`'s own source XML
    // gives (independently recounted, not guessed): `ascii-text.pptx`
    // slide1 and `one-title.pptx` slide1 each author one paragraph with
    // one run; `one-title.pptx`'s own slide layout body placeholder
    // authors one paragraph with zero runs (only `a:endParaRPr`);
    // `three-slides.pptx` reuses `one-title`'s layout/master (no
    // additional text); `minimal.pptx` authors no text anywhere.
    assert_eq!(
        total_paragraphs, 3,
        "expected exactly 3 real paragraphs across 00_smoke's 14 shape-bearing parts"
    );
    assert_eq!(
        total_runs, 2,
        "expected exactly 2 real runs across 00_smoke's 14 shape-bearing parts"
    );
}
