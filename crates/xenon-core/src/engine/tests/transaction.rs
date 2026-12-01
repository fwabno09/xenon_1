//! `apply_transaction` (DM-REQ-17/18).

use super::*;

#[test]
fn apply_transaction_set_run_text_is_the_same_edit_as_the_typed_call() {
    let mut via_txn = open_real_fixture("one-title.pptx");
    let mut direct = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();

    let result = via_txn
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
        ))
        .expect("a real transaction on a real fixture");
    direct
        .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Xenon Rocks")
        .expect("the same edit through the typed method");

    assert_eq!(
        via_txn.document_bytes(),
        direct.document_bytes(),
        "the transaction must produce the identical document"
    );
    assert_eq!(
        touch_rows(via_txn.last_changeset()),
        touch_rows(direct.last_changeset())
    );
    assert_eq!(
        result,
        format!(
            r#"{{"result_version":"0.1","applied":[{{"op":"set_run_text","target":"{hex}:p0:r0"}}],"dirty_parts":["/ppt/slides/slide1.xml"]}}"#
        ),
        "result JSON shape/field order is part of the contract"
    );
}

/// Same equivalence proof for the transform op, and the exact result
/// JSON for a two-op transaction: `applied` keeps both ops in order,
/// `dirty_parts` deduplicates the one part they both touched.
#[test]
fn apply_transaction_dispatches_set_shape_transform_and_dedupes_dirty_parts() {
    let mut via_txn = open_real_fixture("one-title.pptx");
    let mut direct = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();

    let result = via_txn
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":123456,"y":234567}},"rot_60kdeg":1200000}}}},{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Second"}}}}]}}"#
        ))
        .expect("a real two-op transaction");
    direct
        .set_shape_transform(
            SLIDE1_PART,
            one_title_shape(),
            ShapeTransformEdit {
                off: Some((123_456, 234_567)),
                rot_60kdeg: Some(1_200_000),
                ..ShapeTransformEdit::default()
            },
        )
        .expect("typed transform");
    direct
        .set_run_text(SLIDE1_PART, one_title_shape(), 0, 0, "Second")
        .expect("typed run edit");

    assert_eq!(via_txn.document_bytes(), direct.document_bytes());
    assert_eq!(
        touch_rows(via_txn.last_changeset()),
        touch_rows(direct.last_changeset())
    );
    assert_eq!(
        via_txn.last_changeset().touches().len(),
        3,
        "two transform fields plus one run touch"
    );
    assert_eq!(
        result,
        format!(
            r#"{{"result_version":"0.1","applied":[{{"op":"set_shape_transform","target":"{hex}"}},{{"op":"set_run_text","target":"{hex}:p0:r0"}}],"dirty_parts":["/ppt/slides/slide1.xml"]}}"#
        )
    );
}

/// DM-REQ-18, the headline: a transaction whose SECOND op fails leaves
/// nothing of its FIRST behind. The control engine proves op 1 really
/// does change the document, so the rollback below is undoing real work
/// rather than passing vacuously.
#[test]
fn a_failing_second_op_rolls_the_whole_transaction_back() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let hex = one_title_shape().to_hex();
    let first_op = format!(
        r#"{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":123456,"y":234567}}}}}}"#
    );

    let mut control = open_real_fixture("one-title.pptx");
    control
        .apply_transaction(&format!(r#"{{"ops":[{first_op}]}}"#))
        .expect("op 1 alone must apply");
    assert_ne!(
        control.document_bytes(),
        original.as_slice(),
        "precondition: op 1 really does change the document"
    );

    let mut engine = open_real_fixture("one-title.pptx");
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{first_op},{{"set_run_text":{{"target":"{hex}:p0:r99","text":"nope"}}}}]}}"#
        ))
        .expect_err("run ordinal 99 does not exist");

    assert_eq!(err.code(), 6, "the primitive's own E_RANGE, not a new code");
    assert_eq!(err.name(), "E_RANGE");
    assert_eq!(
        engine.document_bytes(),
        original.as_slice(),
        "op 1 must have been rolled back"
    );
    assert!(engine.last_changeset().touches().is_empty());
    assert!(engine.last_changeset().structure().is_empty());
    assert_eq!(engine.slide_count(), 1);
}

/// The rollback restores the state the transaction STARTED from, not
/// the as-opened document — the distinction between a real snapshot and
/// a `reset_mutations` shortcut. A prior `add_slide` must survive a
/// failed transaction whole, log included.
#[test]
fn rollback_restores_the_pre_transaction_state_not_the_as_opened_one() {
    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .add_slide()
        .expect("a mutation before the transaction");
    let before_bytes = engine.document_bytes().to_vec();
    // Owned, because the assertion below outlives the borrow the
    // transaction needs.
    let before_touches: Vec<(String, Option<String>)> = touch_rows(engine.last_changeset())
        .into_iter()
        .map(|(part, path)| (part.to_string(), path.map(str::to_string)))
        .collect();
    let hex = one_title_shape().to_hex();

    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{hex}","off_emu":{{"x":1,"y":2}}}}}},{{"set_run_text":{{"target":"{hex}:p0:r99","text":"nope"}}}}]}}"#
        ))
        .expect_err("run ordinal 99 does not exist");

    assert_eq!(err.code(), 6);
    assert_eq!(engine.document_bytes(), before_bytes.as_slice());
    let after_touches: Vec<(String, Option<String>)> = touch_rows(engine.last_changeset())
        .into_iter()
        .map(|(part, path)| (part.to_string(), path.map(str::to_string)))
        .collect();
    assert_eq!(after_touches, before_touches);
    assert_eq!(engine.last_changeset().structure().len(), 4);
    assert_eq!(
        engine.slide_count(),
        2,
        "the pre-transaction add_slide must survive the rollback"
    );
}

/// A target that is spelled correctly but names no shape is
/// `E_MUTATION_REJECTED` — catalog code 8, produced by the transaction
/// layer's own pre-apply resolution pass, with DM-REQ-17's per-op
/// error detail. Nothing is applied, and the *first* op never runs.
#[test]
fn an_unresolvable_target_is_mutation_rejected_before_anything_applies() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let mut engine = open_real_fixture("one-title.pptx");
    let real = one_title_shape().to_hex();
    let ghost = ObjectId::derive_shape(SLIDE1_PART, 99_999).to_hex();

    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{real}:p0:r0","text":"first"}}}},{{"set_shape_transform":{{"target":"{ghost}","flip_h":true}}}}]}}"#
        ))
        .expect_err("the ghost target must be refused");

    assert_eq!(err.code(), 8);
    assert_eq!(err.name(), "E_MUTATION_REJECTED");
    assert!(
        err.record().contains("\"op_index\":1"),
        "the per-op detail must name the offending op: {}",
        err.record()
    );
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert!(engine.last_changeset().touches().is_empty());
}

/// `reset_all` is how `reset_mutations` crosses the C ABI (App. L C.2's
/// own words). Through a transaction it must do exactly what the typed
/// method does — restore the opened bytes and empty the log — and
/// report no dirty parts, because after a reset none are dirty.
#[test]
fn reset_all_through_a_transaction_restores_the_opened_document() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let mut engine = open_real_fixture("one-title.pptx");

    engine.add_slide().expect("add_slide");
    assert_ne!(engine.document_bytes(), original.as_slice());

    let result = engine
        .apply_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
        .expect("reset_all must apply");

    assert_eq!(
        result,
        r#"{"result_version":"0.1","applied":[{"op":"reset_all"}],"dirty_parts":[]}"#
    );
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert!(engine.last_changeset().touches().is_empty());
    assert!(engine.last_changeset().structure().is_empty());
    assert_eq!(engine.slide_count(), 1);
}

/// A malformed envelope is `E_INVALID_ARG` at the `Engine` surface too,
/// and — parsing preceding every side effect — cannot have applied
/// anything. The empty op list is the boundary case: legal, applies
/// nothing, and says so.
#[test]
fn a_malformed_envelope_is_invalid_arg_and_an_empty_one_is_a_legal_no_op() {
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let mut engine = open_real_fixture("one-title.pptx");

    let err = engine
        .apply_transaction(r#"{"ops":[{"set_run_text":{"text":"no target"}}]}"#)
        .expect_err("a target-less op must be refused");
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert!(engine.last_changeset().touches().is_empty());

    assert_eq!(
        engine
            .apply_transaction(r#"{"ops":[]}"#)
            .expect("an empty op list is a legal transaction"),
        r#"{"result_version":"0.1","applied":[],"dirty_parts":[]}"#
    );
    assert_eq!(engine.document_bytes(), original.as_slice());
}

/// The target resolver is a real search over the whole document, not a
/// re-derivation from a part name the caller handed over — the
/// transaction JSON never names a part at all.
///
/// `corpus/00_smoke/anim-timing.pptx` is the fixture that can prove
/// both halves at once, and its two peculiarities are why it was
/// chosen (both read out of `tools/fixture-src/00_smoke/anim-timing/`
/// before this test was written):
///
/// 1. Slide 1 and slide 2 each author a shape with the **same**
///    `p:cNvPr@id="2"`. Their `ObjectId`s differ only because the part
///    name is inside the derivation key, so landing on the right part
///    cannot be luck.
/// 2. Its `p:sldIdLst` is **reversed** — `sldId 256 -> rId3 ->
///    slides/slide2.xml` comes first — so presentation-order index 0 is
///    slide *2*. Whichever of the two targets this loop is on, one of
///    them is never the first entry, which is what makes the loop over
///    the part list load-bearing rather than decorative. (An earlier
///    version of this test checked only slide 2 and survived
///    sabotaging the resolver down to `take(1)` — precisely because of
///    this reversal.)
#[test]
fn a_target_resolves_to_its_own_slide_part_wherever_that_slide_sits() {
    assert_ne!(
        ObjectId::derive_shape(SLIDE1_PART, 2),
        ObjectId::derive_shape("/ppt/slides/slide2.xml", 2),
        "precondition: the two same-cNvPr-id shapes have different ids"
    );
    for part in [SLIDE1_PART, "/ppt/slides/slide2.xml"] {
        let mut engine = open_real_fixture("anim-timing.pptx");
        let shape = ObjectId::derive_shape(part, 2);

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","off_emu":{{"x":11,"y":22}}}}}}]}}"#,
                shape.to_hex()
            ))
            .unwrap_or_else(|e| panic!("{part}'s own shape must resolve: {e}"));

        assert_eq!(
            touch_rows(engine.last_changeset()),
            vec![(
                part,
                Some(format!("shape({})/spPr/xfrm/off", shape.to_hex()).as_str())
            )],
            "the edit must land on {part}"
        );
    }
}
