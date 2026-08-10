//! Real-file end-to-end proof that `Engine::last_changeset` reports what
//! the engine's mutations ACTUALLY did — SPEC-07's `last_changeset` /
//! SPEC-03 IO-REQ-22, wired for the first time in this workspace (before
//! this slice, every `ChangeSet` in the repo was hand-built inside the
//! test that consumed it).
//!
//! Two independent standards of proof are applied to every case, because
//! "the changeset is non-empty" is worth almost nothing on its own:
//!
//! 1. **Specificity** — the records must name the part, node-path, and
//!    structure of *this* mutation, and a DIFFERENT mutation on the SAME
//!    fixture must produce DIFFERENT records. A canned/constant
//!    implementation passes neither.
//! 2. **Correctness against the bytes** — `(original bytes, post-edit
//!    bytes, recorded changeset)` is fed to
//!    `xenon_core::container_loss::verify_no_silent_loss`, SPEC-03 IO-A4's
//!    real zero-silent-loss detector, which independently re-opens both
//!    packages, diffs every part's decompressed bytes, and demands a
//!    covering record for each delta. It has no idea a changeset was
//!    auto-recorded rather than hand-written. Every test that asserts a
//!    clean result also asserts that the SAME byte pair against an EMPTY
//!    changeset FAILS — otherwise "the detector passed" would prove
//!    nothing more than "there was nothing to detect".
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_core::engine::{Blob, Engine};
use xenon_model::edit::ShapeTransformEdit;
use xenon_model::object_id::ObjectId;
use xenon_opc::changeset::{ChangeSet, StructureChange};

/// `corpus/00_smoke/{name}` — the formal, synthetic, Apache-2.0,
/// manifest-tracked fixture set (D19). A local helper, matching the "own
/// file, own helpers" posture every other test file in this crate takes to
/// stay independent of concurrently-edited siblings.
fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

fn open_engine(fixture: &str) -> (Vec<u8>, Engine) {
    let bytes = corpus_pptx(fixture);
    let engine = Engine::open(
        &[Blob {
            name: "document",
            bytes: &bytes,
        }],
        "{}",
    )
    .unwrap_or_else(|e| panic!("Engine::open({fixture}) must succeed: {}", e.message()));
    (bytes, engine)
}

const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

/// `corpus/00_smoke/one-title.pptx` slide 1's own real title shape
/// (`p:cNvPr id="2"`, "Title 1", holding `<a:t>Hello Xenon</a:t>`) and
/// `corpus/00_smoke/ascii-text.pptx` slide 1's own real `TextBox 1` (also
/// `p:cNvPr id="2"`, carrying a real `a:xfrm`) — both confirmed against
/// `tools/fixture-src/00_smoke/*/ppt/slides/slide1.xml` before writing
/// this file.
const SLIDE1_SHAPE_CNVPR_ID: u32 = 2;

/// The detector must reject this exact byte pair when handed an EMPTY
/// changeset. Asserting this alongside every clean run is what turns "the
/// detector passed" into "the detector passed BECAUSE of the recorded
/// changeset" — without it, a mutation that silently changed nothing at
/// all would sail through.
fn assert_deltas_are_real(original: &[u8], edited: &[u8]) {
    let err = verify_no_silent_loss(original, edited, &ChangeSet::new()).expect_err(
        "sanity: the mutation must have produced real byte deltas that an empty \
         changeset fails to explain",
    );
    assert_eq!(err.name(), "E_SERIALIZE");
}

/// Headline proof, op 1 (SPEC-07's frozen `set_run_text`): a real edit
/// through the real `Engine` on a real fixture records exactly one touch,
/// naming the exact part and the exact run — and that recorded changeset
/// satisfies IO-A4's detector against the real bytes.
#[test]
fn engine_set_run_text_records_that_specific_run_and_explains_the_real_bytes() {
    let (original, mut engine) = open_engine("one-title.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, SLIDE1_SHAPE_CNVPR_ID);

    assert!(
        engine.last_changeset().touches().is_empty(),
        "a freshly opened engine must have recorded nothing"
    );

    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
        .expect("set_run_text on the fixture's real title run must succeed");

    let touches = engine.last_changeset().touches();
    assert_eq!(touches.len(), 1, "exactly one part was edited");
    assert_eq!(touches[0].part, SLIDE1_PART);
    let node_path = touches[0]
        .node_path
        .as_deref()
        .expect("a run-text touch must carry a node-path");
    assert!(
        node_path.contains(&shape_id.to_hex()),
        "the node-path must name the shape actually edited: {node_path}"
    );
    assert!(
        node_path.ends_with("/a:p[0]/a:r[0]/a:t"),
        "the node-path must name the run actually edited: {node_path}"
    );
    assert!(
        engine.last_changeset().structure().is_empty(),
        "a run-text edit adds/removes/renames nothing"
    );

    // The bytes really moved, and the recorded changeset really explains
    // them — checked by SPEC-03 IO-A4's own detector, not by this test.
    assert_ne!(engine.document_bytes(), &original[..]);
    assert_deltas_are_real(&original, engine.document_bytes());
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        engine.last_changeset(),
    )
    .expect("the auto-recorded changeset must explain every real delta");
}

/// Headline proof, op 2 (SPEC-07's frozen `set_shape_transform`): the SAME
/// standard applied to a structurally different op on a different fixture,
/// so op 1's result cannot be an accident of one write primitive.
#[test]
fn engine_set_shape_transform_records_that_specific_shape_and_explains_the_real_bytes() {
    let (original, mut engine) = open_engine("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, SLIDE1_SHAPE_CNVPR_ID);

    engine
        .set_shape_transform(
            SLIDE1_PART,
            shape_id,
            ShapeTransformEdit {
                // The fixture's own a:off is x="914400" y="914400".
                off: Some((1_828_800, 2_743_200)),
                ..Default::default()
            },
        )
        .expect("set_shape_transform on the fixture's real TextBox must succeed");

    let touches = engine.last_changeset().touches();
    assert_eq!(touches.len(), 1);
    assert_eq!(touches[0].part, SLIDE1_PART);
    let node_path = touches[0].node_path.as_deref().expect("node-path present");
    assert!(node_path.contains(&shape_id.to_hex()), "{node_path}");
    assert!(node_path.ends_with("/p:spPr/a:xfrm"), "{node_path}");

    assert_deltas_are_real(&original, engine.document_bytes());
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        engine.last_changeset(),
    )
    .expect("the auto-recorded changeset must explain the real transform delta");
}

/// Headline proof, op 3 (`add_slide`): the only op in the engine that
/// produces STRUCTURAL records. Four new-structure records plus three
/// touches, every one of them load-bearing — this op rewrites three
/// pre-existing parts and adds two new ones, so a changeset missing any
/// single record would leave the detector with an unexplained delta.
///
/// Also proves the engine's own state stays coherent across the mutation:
/// `slide_count` (which reads the re-lifted `Package`, a completely
/// independent path from the changeset) goes 3 -> 4.
#[test]
fn engine_add_slide_records_the_real_structure_and_explains_every_delta() {
    let (original, mut engine) = open_engine("three-slides.pptx");
    assert_eq!(engine.slide_count(), 3);

    let new_part = engine.add_slide().expect("add_slide must succeed");
    assert_eq!(new_part, "/ppt/slides/slide4.xml");
    assert_eq!(
        engine.slide_count(),
        4,
        "the engine's lifted package must have been re-opened from the new bytes"
    );

    let cs = engine.last_changeset();
    assert!(cs.covers_part_added("/ppt/slides/slide4.xml"));
    assert!(cs.covers_part_added("/ppt/slides/_rels/slide4.xml.rels"));
    assert!(
        !cs.covers_part_added("/ppt/slides/slide5.xml"),
        "nothing that was not added may be claimed as added"
    );

    // The RelAdded record must carry a real rId on the real rels part --
    // not a placeholder, and not a guess.
    let rel_ids: Vec<&str> = cs
        .structure()
        .iter()
        .filter_map(|s| match s {
            StructureChange::RelAdded { part, rel_id }
                if part == "/ppt/_rels/presentation.xml.rels" =>
            {
                Some(rel_id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(rel_ids.len(), 1, "exactly one relationship was minted");
    assert!(
        rel_ids[0].starts_with("rId") && rel_ids[0].len() > 3,
        "the recorded rel id must look like a real minted rId: {:?}",
        rel_ids[0]
    );

    assert!(cs
        .structure()
        .contains(&StructureChange::ContentTypeChanged {
            key: "/ppt/slides/slide4.xml".to_string()
        }));

    let touched: Vec<&str> = cs.touches().iter().map(|t| t.part.as_str()).collect();
    assert_eq!(
        touched,
        vec![
            "/ppt/presentation.xml",
            "/ppt/_rels/presentation.xml.rels",
            "/[Content_Types].xml",
        ],
        "the three pre-existing parts this op rewrites must each be touched"
    );

    assert_deltas_are_real(&original, engine.document_bytes());
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        engine.last_changeset(),
    )
    .expect("the auto-recorded structural changeset must explain every real delta");
}

/// **The "not a canned value" test.** Same fixture, same starting state,
/// two DIFFERENT mutations — the changeset must reflect whichever one was
/// actually performed, and the two results must not resemble each other.
///
/// Run three ways so no single mechanism can be the reason it passes:
/// (a) two independent engines over the same fixture bytes; (b) one engine
/// mutated, `reset_mutations`, then mutated differently; (c) the second
/// engine's changeset must NOT satisfy the first engine's bytes.
#[test]
fn a_different_mutation_yields_a_different_changeset_not_a_canned_one() {
    // ---- (a) two engines, two different ops.
    let (_, mut engine_text) = open_engine("ascii-text.pptx");
    let (_, mut engine_slide) = open_engine("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, SLIDE1_SHAPE_CNVPR_ID);

    engine_text
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "text op")
        .expect("run-text op must succeed");
    engine_slide.add_slide().expect("add-slide op must succeed");

    assert_eq!(engine_text.last_changeset().touches().len(), 1);
    assert!(engine_text.last_changeset().structure().is_empty());
    assert_eq!(engine_slide.last_changeset().touches().len(), 3);
    assert_eq!(engine_slide.last_changeset().structure().len(), 4);
    assert_ne!(
        engine_text.last_changeset(),
        engine_slide.last_changeset(),
        "two genuinely different mutations must not produce equal changesets"
    );

    // ---- (c) cross-check: the add_slide changeset must NOT explain the
    // run-text engine's bytes, and vice versa. This is the sharpest form of
    // "it is recording, not returning a constant" -- the records are
    // specific enough that swapping them breaks the detector.
    let err = verify_no_silent_loss(
        engine_text.original_document_bytes(),
        engine_text.document_bytes(),
        engine_slide.last_changeset(),
    )
    .expect_err("the add_slide changeset must not explain a run-text edit's bytes");
    assert_eq!(err.name(), "E_SERIALIZE");
    assert!(
        err.message().contains(SLIDE1_PART),
        "the unexplained delta must be the run-text edit's own part: {}",
        err.message()
    );

    // ---- (b) one engine: op A, reset, op B. The changeset must describe
    // B alone -- no residue of A, no accumulation across the reset.
    let (original, mut engine) = open_engine("ascii-text.pptx");
    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "first op")
        .expect("op A must succeed");
    let after_a = engine.last_changeset().clone();
    assert_eq!(after_a.touches().len(), 1);
    assert!(after_a.structure().is_empty());

    engine.reset_mutations();
    assert_eq!(
        engine.document_bytes(),
        &original[..],
        "reset must restore the as-opened bytes"
    );
    assert_eq!(engine.last_changeset(), &ChangeSet::new());

    engine.add_slide().expect("op B must succeed");
    let after_b = engine.last_changeset();
    assert_ne!(
        &after_a, after_b,
        "after a different mutation the changeset must describe THAT one"
    );
    assert_eq!(after_b.structure().len(), 4, "op B's structural records");
    assert!(
        after_b
            .touches()
            .iter()
            .all(|t| t.part != SLIDE1_PART || t.node_path.is_none()),
        "no run-level touch from op A may survive the reset: {:?}",
        after_b.touches()
    );
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        after_b,
    )
    .expect("op B's own changeset must explain op B's own bytes");
}

/// Two mutations in ONE engine session accumulate — the second must not
/// overwrite, collapse into, or deduplicate against the first, and the
/// combined changeset must explain the combined byte deltas.
#[test]
fn two_mutations_in_one_session_accumulate_and_jointly_explain_the_bytes() {
    let (original, mut engine) = open_engine("ascii-text.pptx");
    let shape_id = ObjectId::derive_shape(SLIDE1_PART, SLIDE1_SHAPE_CNVPR_ID);

    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "first")
        .expect("run-text op must succeed");
    engine.add_slide().expect("add-slide op must succeed");
    engine
        .set_shape_transform(
            SLIDE1_PART,
            shape_id,
            ShapeTransformEdit {
                off: Some((3_657_600, 1_371_600)),
                ..Default::default()
            },
        )
        .expect("transform op must succeed");

    let cs = engine.last_changeset();
    assert_eq!(
        cs.touches().len(),
        5,
        "1 (run text) + 3 (add slide) + 1 (transform), in order: {:?}",
        cs.touches()
    );
    assert_eq!(cs.touches()[0].part, SLIDE1_PART);
    assert!(cs.touches()[0]
        .node_path
        .as_deref()
        .unwrap()
        .ends_with("/a:t"));
    assert_eq!(cs.touches()[4].part, SLIDE1_PART);
    assert!(cs.touches()[4]
        .node_path
        .as_deref()
        .unwrap()
        .ends_with("/a:xfrm"));
    assert_ne!(
        cs.touches()[0].node_path,
        cs.touches()[4].node_path,
        "the first touch must not have been overwritten by the last"
    );

    assert_deltas_are_real(&original, engine.document_bytes());
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        cs,
    )
    .expect("three accumulated ops must jointly explain every real delta");
}

/// A REJECTED mutation must leave the engine byte-identical, model-
/// identical, and record-free. A changeset entry for an edit that never
/// happened is worse than no changeset at all: it would let the detector
/// wave through some other, genuinely unexplained delta on that part.
#[test]
fn a_rejected_mutation_records_nothing_and_leaves_the_engine_untouched() {
    let (original, mut engine) = open_engine("one-title.pptx");
    let real_shape = ObjectId::derive_shape(SLIDE1_PART, SLIDE1_SHAPE_CNVPR_ID);

    // 1. A shape that does not exist -> E_UNKNOWN_OBJECT.
    let missing = ObjectId::derive_shape(SLIDE1_PART, 9_999);
    let err = engine
        .set_run_text(SLIDE1_PART, missing, 0, 0, "nope")
        .expect_err("editing a nonexistent shape must fail");
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
    assert_eq!(err.code(), 7);

    // 2. A real shape at a paragraph index past the end -> E_RANGE.
    let err = engine
        .set_run_text(SLIDE1_PART, real_shape, 7, 0, "nope")
        .expect_err("editing past the last paragraph must fail");
    assert_eq!(err.name(), "E_RANGE");
    assert_eq!(err.code(), 6);

    // 3. A real shape, but nothing actually requested -> the mutation is
    // rejected and, crucially, nothing is recorded.
    let err = engine
        .set_shape_transform(SLIDE1_PART, real_shape, ShapeTransformEdit::default())
        .expect_err("an empty transform edit must be rejected");
    assert_eq!(err.name(), "E_MUTATION_REJECTED");
    assert_eq!(err.code(), 8);

    assert!(
        engine.last_changeset().touches().is_empty()
            && engine.last_changeset().structure().is_empty(),
        "three failed mutations must have recorded nothing: {:?}",
        engine.last_changeset()
    );
    assert_eq!(engine.document_bytes(), &original[..]);
    assert_eq!(engine.slide_count(), 1);
    verify_no_silent_loss(
        engine.original_document_bytes(),
        engine.document_bytes(),
        engine.last_changeset(),
    )
    .expect("an unmutated engine has no deltas to explain");
}
