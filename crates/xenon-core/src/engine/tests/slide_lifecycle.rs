//! Reordering, deleting and duplicating slides.

use super::*;

/// **Reordering moves the slide, and touches nothing else.**
///
/// Asserted through presentation ORDER rather than part names, because
/// the two are independent: `slide3.xml` being first is not a bug, it
/// is the whole point of `p:sldIdLst`. The part set is asserted
/// unchanged separately, which is the other half of the claim.
#[test]
fn reorder_slide_moves_the_slide_and_leaves_the_parts_alone() {
    let mut engine = marked_three_slides();
    let before = slide_texts(&mut engine);
    assert_eq!(
        before,
        vec![
            "/ppt/slides/slide1.xml",
            "/ppt/slides/slide2.xml",
            "/ppt/slides/slide3.xml"
        ]
    );

    engine
        .apply_transaction(r#"{"ops":[{"reorder_slide":{"slide":2,"to":0}}]}"#)
        .expect("reorder must apply");

    let after = slide_texts(&mut engine);
    assert_eq!(
        after,
        vec![
            "/ppt/slides/slide3.xml",
            "/ppt/slides/slide1.xml",
            "/ppt/slides/slide2.xml"
        ],
        "the third slide must now be first, with the others shifted down"
    );
    assert_eq!(
        engine.slide_count(),
        3,
        "reordering adds and removes nothing"
    );
}

/// **Deleting removes all four things that made the slide exist.**
///
/// The `p:sldId` entry is the visible one; the relationship, the part
/// (with its own `_rels`) and the content-type override are the three
/// that produce a package which opens but is wrong if left behind. An
/// orphaned override in particular is the kind of thing a validator
/// catches and a renderer silently ignores, so it is asserted here
/// rather than assumed.
#[test]
fn delete_slide_removes_the_entry_the_part_the_rel_and_the_override() {
    let mut engine = marked_three_slides();
    engine
        .apply_transaction(r#"{"ops":[{"delete_slide":{"slide":1}}]}"#)
        .expect("delete must apply");

    assert_eq!(engine.slide_count(), 2);
    assert_eq!(
        slide_texts(&mut engine),
        vec!["/ppt/slides/slide1.xml", "/ppt/slides/slide3.xml"],
        "the middle slide is gone and the third is NOT renumbered"
    );

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&bytes, &limits).expect("read back");
    let names: Vec<String> = inventory
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .collect();
    assert!(
        !names.iter().any(|n| n == "/ppt/slides/slide2.xml"),
        "the slide part must be gone: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|n| n == "/ppt/slides/_rels/slide2.xml.rels"),
        "its rels part must be gone too: {names:?}"
    );

    let ct = part_text(&bytes, "/[Content_Types].xml");
    assert!(
        !ct.contains("/ppt/slides/slide2.xml"),
        "the content-type override must be gone:\n{ct}"
    );
    let pres_rels = part_text(&bytes, "/ppt/_rels/presentation.xml.rels");
    assert!(
        !pres_rels.contains("slides/slide2.xml"),
        "no relationship may still point at the deleted part:\n{pres_rels}"
    );
}

/// The last slide cannot be deleted: `CT_SlideIdList` requires one,
/// so an empty deck is not a document this engine can write.
#[test]
fn delete_slide_refuses_the_only_slide() {
    let mut engine = open_real_fixture("one-title.pptx");
    assert_eq!(engine.slide_count(), 1);
    let err = engine
        .apply_transaction(r#"{"ops":[{"delete_slide":{"slide":0}}]}"#)
        .expect_err("deleting the only slide must be refused");
    assert!(
        err.message().contains("only slide"),
        "the refusal should say why: {}",
        err.message()
    );
    assert_eq!(engine.slide_count(), 1, "and the deck is untouched");
}

/// **A duplicate is independent of its source.**
///
/// `derive_shape` keys on `(part_name, cNvPr id)`, and the copy is a
/// different part, so identical ids inside it resolve to different
/// objects with nothing renumbered. That is the property that makes
/// the copy editable on its own, so it is checked by actually editing
/// the copy and asserting the original did not follow.
#[test]
fn duplicate_slide_inserts_after_the_source_and_is_independently_editable() {
    let mut engine = marked_three_slides();
    engine
        .apply_transaction(r#"{"ops":[{"duplicate_slide":{"slide":0}}]}"#)
        .expect("duplicate must apply");

    assert_eq!(engine.slide_count(), 4);
    let order = slide_texts(&mut engine);
    assert_eq!(
        order[0], "/ppt/slides/slide1.xml",
        "the source stays where it was"
    );
    assert_eq!(
        order[1], "/ppt/slides/slide4.xml",
        "the copy is inserted DIRECTLY after it, not appended: {order:?}"
    );

    let source_id = first_shape_id(&mut engine, 0);
    let copy_id = first_shape_id(&mut engine, 1);
    assert_ne!(
        source_id, copy_id,
        "a copy in a different part must mint different object ids"
    );

    let txn =
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{copy_id}:p0:r0","text":"EDITED"}}}}]}}"#);
    engine.apply_transaction(&txn).expect("edit the copy");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let source_xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    let copy_xml = part_text(&bytes, "/ppt/slides/slide4.xml");
    assert!(copy_xml.contains("EDITED"), "the copy took the edit");
    assert!(
        source_xml.contains("ALPHA") && !source_xml.contains("EDITED"),
        "the source must not have followed the copy's edit"
    );
}

/// **Every slide-lifecycle op refuses an index past the end, and all
/// of them the same way.**
///
/// Through `apply_transaction` that is `E_MUTATION_REJECTED` from the
/// pre-pass, which rejects the whole transaction before applying any
/// of it and names the op and the real slide count. The direct
/// `Engine` methods have no pre-pass, so the model's own `E_RANGE`
/// surfaces there instead; both are pinned below, because a caller
/// reading either doc comment should find it true.
///
/// `reorder_slide` appears twice on purpose. It names two ordinals,
/// and until `destination_slide_index` existed its `to` reached the
/// model while its `slide` did not -- so one op refused the same kind
/// of wrong number with two different codes depending on which field
/// held it.
#[test]
fn slide_lifecycle_ops_refuse_an_index_past_the_end() {
    for txn in [
        r#"{"ops":[{"delete_slide":{"slide":9}}]}"#,
        r#"{"ops":[{"duplicate_slide":{"slide":9}}]}"#,
        r#"{"ops":[{"reorder_slide":{"slide":0,"to":9}}]}"#,
        r#"{"ops":[{"reorder_slide":{"slide":9,"to":0}}]}"#,
    ] {
        let mut engine = marked_three_slides();
        let err = engine
            .apply_transaction(txn)
            .expect_err("an index past the end must be refused");
        assert_eq!(
            err.name(),
            "E_MUTATION_REJECTED",
            "{txn} should be refused by the pre-pass: {}",
            err.message()
        );
        assert!(
            err.message().contains("3 slide(s)"),
            "the refusal should name the real count: {}",
            err.message()
        );
        assert_eq!(engine.slide_count(), 3, "and the deck is untouched");
    }

    // The direct methods, which have no pre-pass in front of them.
    let mut engine = marked_three_slides();
    for err in [
        engine.delete_slide(9).expect_err("delete past the end"),
        engine
            .duplicate_slide(9)
            .expect_err("duplicate past the end"),
        engine
            .reorder_slide(0, 9)
            .expect_err("reorder past the end"),
    ] {
        assert_eq!(
            err.name(),
            "E_RANGE",
            "the direct methods surface the model's own code: {}",
            err.message()
        );
    }
    assert_eq!(engine.slide_count(), 3, "and the deck is still untouched");
}
