//! Mutations and the ChangeSet they declare (API-REQ-17).

use super::*;

/// API-REQ-17's own "empty list ... for an untouched document".
#[test]
fn last_changeset_is_empty_on_a_freshly_opened_document() {
    let engine = open_real_fixture("one-title.pptx");
    assert!(engine.last_changeset().touches().is_empty());
    assert!(engine.last_changeset().structure().is_empty());
}

/// A real structural mutation through the real `Engine` surface: the
/// log names the parts/rel/content-type key this call actually minted
/// on THIS fixture, and the engine's own read path sees the new slide.
#[test]
fn add_slide_records_what_it_minted_and_the_slide_count_follows() {
    let mut engine = open_real_fixture("one-title.pptx");
    assert_eq!(engine.slide_count(), 1);

    let new_part = engine.add_slide().expect("add_slide on a real fixture");

    assert_eq!(new_part, "/ppt/slides/slide2.xml");
    assert_eq!(engine.slide_count(), 2);
    assert_eq!(
        touch_rows(engine.last_changeset()),
        vec![
            ("/ppt/presentation.xml", Some("sldIdLst/sldId(257)")),
            (
                "/ppt/_rels/presentation.xml.rels",
                Some("Relationships/Relationship(rId3)")
            ),
            (
                "/[Content_Types].xml",
                Some("Types/Override(/ppt/slides/slide2.xml)")
            ),
        ]
    );
    assert!(engine
        .last_changeset()
        .covers_part_added("/ppt/slides/slide2.xml"));
    assert!(engine
        .last_changeset()
        .covers_part_added("/ppt/slides/_rels/slide2.xml.rels"));
    assert_eq!(engine.last_changeset().structure().len(), 4);
}

/// The same fixture, a DIFFERENT mutation: the log now describes THAT
/// one instead — one content touch on the edited slide, and nothing
/// structural at all. Paired with the `add_slide` test above, this is
/// the "really recording, not returning a canned value" contrast at
/// the `Engine` surface.
#[test]
fn set_run_text_records_that_mutation_instead_not_the_add_slide_one() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape_id = one_title_shape();

    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Xenon Rocks")
        .expect("a real run edit on a real fixture");

    assert_eq!(
        touch_rows(engine.last_changeset()),
        vec![(
            SLIDE1_PART,
            Some(format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex()).as_str())
        )]
    );
    assert!(
        engine.last_changeset().structure().is_empty(),
        "a run-text edit must declare no structural change"
    );
    assert_eq!(engine.slide_count(), 1, "no slide was added");
}

/// API-REQ-17's "*all* transactions since open ... in order": two
/// different mutations in one session both survive, in the order they
/// were applied, with neither erasing the other.
#[test]
fn successive_mutations_accumulate_in_order() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape_id = one_title_shape();

    engine.add_slide().expect("add_slide");
    engine
        .set_run_text(SLIDE1_PART, shape_id, 0, 0, "Second")
        .expect("run edit after add_slide");

    let expected_run_path = format!("shape({})/txBody/p[0]/r[0]/t", shape_id.to_hex());
    assert_eq!(
        touch_rows(engine.last_changeset()),
        vec![
            ("/ppt/presentation.xml", Some("sldIdLst/sldId(257)")),
            (
                "/ppt/_rels/presentation.xml.rels",
                Some("Relationships/Relationship(rId3)")
            ),
            (
                "/[Content_Types].xml",
                Some("Types/Override(/ppt/slides/slide2.xml)")
            ),
            (SLIDE1_PART, Some(expected_run_path.as_str())),
        ],
        "the run-text touch must follow the add_slide touches, not \
             replace them"
    );
    assert_eq!(engine.last_changeset().structure().len(), 4);
    assert_eq!(engine.slide_count(), 2);
}

/// `reset_mutations` restores the opened document byte-for-byte AND
/// empties the log — the "or since `reset_mutations`" half of
/// API-REQ-17.
#[test]
fn reset_mutations_restores_the_opened_document_and_empties_the_log() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let mut engine = open_real_fixture("one-title.pptx");

    engine.add_slide().expect("add_slide");
    assert_eq!(engine.slide_count(), 2);
    assert_ne!(engine.document_bytes(), original.as_slice());

    engine.reset_mutations();

    assert_eq!(engine.slide_count(), 1);
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert!(engine.last_changeset().touches().is_empty());
    assert!(engine.last_changeset().structure().is_empty());
}

/// Mutations applied AFTER a reset start a fresh log — and mint from
/// the restored document, not from the discarded one (so the new slide
/// is `slide2` again, not `slide3`).
#[test]
fn mutations_after_a_reset_start_a_fresh_log_from_the_restored_document() {
    let mut engine = open_real_fixture("one-title.pptx");

    engine.add_slide().expect("first add_slide");
    engine.reset_mutations();
    let second = engine.add_slide().expect("add_slide after reset");

    assert_eq!(second, "/ppt/slides/slide2.xml");
    assert_eq!(engine.last_changeset().touches().len(), 3);
    assert_eq!(engine.last_changeset().structure().len(), 4);
    assert_eq!(engine.slide_count(), 2);
}

/// A rejected mutation must leave the session exactly as it was: no
/// log entry, no byte change, no slide-count change. `adopt_mutation`
/// is never reached, so there is nothing to half-apply.
#[test]
fn a_rejected_mutation_leaves_the_session_completely_untouched() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let mut engine = open_real_fixture("one-title.pptx");
    let bogus = ObjectId::derive_shape(SLIDE1_PART, 99_999);

    let err = engine
        .set_run_text(SLIDE1_PART, bogus, 0, 0, "nope")
        .expect_err("an unknown shape id must be rejected");

    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
    assert!(engine.last_changeset().touches().is_empty());
    assert!(engine.last_changeset().structure().is_empty());
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert_eq!(engine.slide_count(), 1);
}

/// An out-of-range run index is `E_RANGE`, not `E_UNKNOWN_OBJECT` —
/// the catalog split `map_edit_error`'s own doc comment describes,
/// exercised through a real call on a real fixture (the shape and
/// paragraph both genuinely exist; only the run ordinal does not).
#[test]
fn an_out_of_range_run_index_is_e_range_through_the_engine() {
    let mut engine = open_real_fixture("one-title.pptx");
    let err = engine
        .set_run_text(SLIDE1_PART, one_title_shape(), 0, 99, "nope")
        .expect_err("run index 99 must be rejected");
    assert_eq!(err.code(), 6);
    assert_eq!(err.name(), "E_RANGE");
    assert!(engine.last_changeset().touches().is_empty());
}

/// The transform op records per-field, through the real `Engine`
/// surface: a move-plus-rotate declares exactly two touches, in apply
/// order, and nothing structural.
#[test]
fn set_shape_transform_records_one_touch_per_applied_field() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape_id = one_title_shape();

    engine
        .set_shape_transform(
            SLIDE1_PART,
            shape_id,
            ShapeTransformEdit {
                off: Some((123_456, 234_567)),
                rot_60kdeg: Some(1_200_000),
                ..ShapeTransformEdit::default()
            },
        )
        .expect("a real transform on a real fixture");

    let hex = shape_id.to_hex();
    assert_eq!(
        touch_rows(engine.last_changeset()),
        vec![
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm/off").as_str())
            ),
            (
                SLIDE1_PART,
                Some(format!("shape({hex})/spPr/xfrm@rot").as_str())
            ),
        ]
    );
    assert!(engine.last_changeset().structure().is_empty());
}
