//! Duplicates, z-order, style ops, paragraph and run lifecycle,
//! hyperlinks, groups and new slides.

use super::*;

/// `duplicate_shape` reports an id that resolves, and the copy is a
/// separate, independently editable shape rather than a second name for
/// the same one.
///
/// The second half is the part worth testing: editing the copy must
/// leave the original alone. A "duplicate" that aliased would satisfy
/// every assertion about counts and ids.
#[test]
fn a_duplicated_shape_is_independently_editable_from_its_original() {
    let mut engine = open_real_fixture("one-title.pptx");
    let original = one_title_shape().to_hex();

    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"duplicate_shape":{{"target":"{original}"}}}}]}}"#
        ))
        .expect("duplicate_shape must succeed");
    let copy = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("duplicate_shape must report the copy's id")
        .to_string();
    assert_ne!(copy, original, "the copy must have its own identity");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{copy}:p0:r0","text":"only the copy"}}}}]}}"#
        ))
        .expect("the copy must be editable");

    let copy_text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{copy}"}}"#))
        .expect("the copy's text");
    let original_text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{original}"}}"#))
        .expect("the original's text");
    assert!(copy_text.contains("only the copy"), "{copy_text}");
    assert!(
        !original_text.contains("only the copy"),
        "editing the copy must not touch the original: {original_text}"
    );
}

/// `reorder_shape_z` really moves the shape in document order, and a
/// move already at the boundary succeeds while changing nothing.
///
/// Z-order in PresentationML *is* document order within a parent, so
/// the model view's shape list order is the observable under test.
#[test]
fn reorder_shape_z_moves_document_order_and_no_ops_at_the_boundary() {
    let mut engine = open_real_fixture("one-title.pptx");
    let first = one_title_shape().to_hex();

    // Two shapes, so there is an order to change at all.
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"duplicate_shape":{{"target":"{first}"}}}}]}}"#
        ))
        .expect("duplicate to create a second shape");
    let second = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created id")
        .to_string();

    let order = |engine: &mut Engine| -> Vec<String> {
        let view = engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view");
        // Keyed on the `node_kind` that follows a SHAPE's id, not on a
        // positional skip: the view names the slide's own id and the
        // layout ref's before the shapes array, so counting from the
        // front silently picked up the layout.
        view.split(r#""object_id":""#)
            .skip(1)
            .filter(|chunk| chunk.contains(r#""node_kind""#))
            .filter_map(|chunk| chunk.split('"').next().map(str::to_string))
            .collect()
    };
    assert_eq!(order(&mut engine), vec![first.clone(), second.clone()]);

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"reorder_shape_z":{{"target":"{first}","direction":"front"}}}}]}}"#
        ))
        .expect("moving the first shape to the front");
    assert_eq!(
        order(&mut engine),
        vec![second.clone(), first.clone()],
        "to-front must put it last in document order"
    );

    // Already at the front: a documented no-op, and a success.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"reorder_shape_z":{{"target":"{first}","direction":"forward"}}}}]}}"#
        ))
        .expect("a boundary move must succeed rather than error");
    assert_eq!(
        order(&mut engine),
        vec![second, first],
        "a no-op move must leave the order alone"
    );
}

/// Every one of the five new ops declares what it did — DM-REQ-17's
/// ChangeSet condition, checked op by op rather than in aggregate.
///
/// The counts are exact. `set_run_style` contributes one touch PER
/// APPLIED FIELD (three here), which is what lets an audit trail tell a
/// bolding from a recolouring; the rest contribute one each.
#[test]
fn each_new_style_op_declares_its_own_change() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_style":{{"target":"{hex}:p0:r0","bold":true,"size_centipt":2400,"color_rgb":"112233"}}}}]}}"#
        ))
        .expect("set_run_style");
    assert_eq!(
        engine.last_changeset().touches().len(),
        3,
        "one touch per applied field: colour, bold, size"
    );

    let mut engine = open_real_fixture("one-title.pptx");
    for (txn, label) in [
        (
            format!(
                r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":"left"}}}}]}}"#
            ),
            "set_paragraph_align",
        ),
        (
            format!(r#"{{"ops":[{{"set_shape_fill":{{"target":"{hex}","fill":"none"}}}}]}}"#),
            "set_shape_fill",
        ),
        (
            format!(r#"{{"ops":[{{"reorder_shape_z":{{"target":"{hex}","direction":"back"}}}}]}}"#),
            "reorder_shape_z",
        ),
    ] {
        let before = engine.last_changeset().touches().len();
        engine.apply_transaction(&txn).unwrap_or_else(|e| {
            panic!("{label} must succeed: {}", e.record());
        });
        assert_eq!(
            engine.last_changeset().touches().len(),
            before + 1,
            "{label} must declare exactly one touch"
        );
    }
    assert!(
        engine.last_changeset().structure().is_empty(),
        "none of these three touches the package's part or rel set"
    );
}

/// Text structure round-trips: insert a paragraph and a run, read them
/// back at the indices they were inserted at, then delete both and get
/// the original text model back.
///
/// The round-trip is the assertion that matters. Checking only that an
/// insert "succeeded" would pass against an implementation that put the
/// paragraph somewhere else entirely.
#[test]
fn paragraph_and_run_lifecycle_round_trips_through_the_model() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    let text_of = |engine: &mut Engine| -> Vec<(String, String)> {
        let view = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
            .expect("a text model view");
        view.split(r#""key":""#)
            .skip(1)
            .filter_map(|chunk| {
                let key = chunk.split('"').next()?.to_string();
                let text = chunk
                    .split(r#""text":""#)
                    .nth(1)?
                    .split('"')
                    .next()?
                    .to_string();
                Some((key, text))
            })
            .collect()
    };
    let before = text_of(&mut engine);
    assert_eq!(before.len(), 1, "the fixture starts with one run");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"insert_paragraph":{{"target":"{hex}","at":1,"text":"second line"}}}}]}}"#
        ))
        .expect("insert_paragraph");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"insert_run":{{"target":"{hex}:p0","at":1,"text":" and more"}}}}]}}"#
        ))
        .expect("insert_run");

    let grown = text_of(&mut engine);
    assert_eq!(
        grown.len(),
        3,
        "one more paragraph and one more run: {grown:?}"
    );
    assert!(
        grown
            .iter()
            .any(|(k, t)| k.ends_with(":p0:r1") && t == " and more"),
        "the run landed at the index it was inserted at: {grown:?}"
    );
    assert!(
        grown
            .iter()
            .any(|(k, t)| k.ends_with(":p1:r0") && t == "second line"),
        "the paragraph landed at the index it was inserted at: {grown:?}"
    );

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_run":{{"target":"{hex}:p0:r1"}}}}]}}"#
        ))
        .expect("delete_run");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_paragraph":{{"target":"{hex}:p1"}}}}]}}"#
        ))
        .expect("delete_paragraph");
    assert_eq!(
        text_of(&mut engine),
        before,
        "inserting then deleting must return the text model to where it started"
    );
}

/// **The hyperlink op's four cases, each producing the declaration the
/// doc comment's table promises.**
///
/// This is the only op that can add AND remove a relationship, so it is
/// the only place `RelRemoved` is reachable at all — the replace case
/// must record both, or a supervisor cannot explain why an `r:id` they
/// had seen vanished.
#[test]
fn the_hyperlink_op_declares_every_relationship_it_touches() {
    use xenon_opc::changeset::StructureChange;
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    let rels = "/ppt/slides/_rels/slide1.xml.rels";

    let structure_of = |engine: &Engine| -> Vec<(&'static str, String)> {
        engine
            .last_changeset()
            .structure()
            .iter()
            .filter_map(|c| match c {
                StructureChange::RelAdded { rel_id, .. } => Some(("added", rel_id.clone())),
                StructureChange::RelRemoved { rel_id, .. } => Some(("removed", rel_id.clone())),
                _ => None,
            })
            .collect()
    };

    // 1. Set on a run with no link: one addition.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com/one"}}}}]}}"#
        ))
        .expect("setting a first link");
    let after_first = structure_of(&engine);
    assert_eq!(after_first.len(), 1, "one addition: {after_first:?}");
    assert_eq!(after_first[0].0, "added");
    let first_rid = after_first[0].1.clone();
    // The rels part is dirty too, which is what keeps the serialize
    // gate from seeing an unexplained member.
    assert!(
        engine
            .last_changeset()
            .touches()
            .iter()
            .any(|t| t.part == rels),
        "the rels member must be declared touched"
    );

    // 2. Replace it: a removal AND an addition.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com/two"}}}}]}}"#
        ))
        .expect("replacing the link");
    let after_replace = structure_of(&engine);
    assert_eq!(
        after_replace.len(),
        3,
        "the first addition plus a removal and an addition: {after_replace:?}"
    );
    assert_eq!(after_replace[1].0, "removed");
    assert_eq!(
        after_replace[1].1, first_rid,
        "the OLD rid is the one removed"
    );
    assert_eq!(after_replace[2].0, "added");

    // 3. Clear it: a removal, no addition.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":null}}}}]}}"#
        ))
        .expect("clearing the link");
    let after_clear = structure_of(&engine);
    assert_eq!(after_clear.len(), 4, "one more removal: {after_clear:?}");
    assert_eq!(after_clear[3].0, "removed");

    // 4. Clear again: refused, because there is nothing to clear.
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":null}}}}]}}"#
        ))
        .expect_err("clearing a link that is not there must be refused");
    assert!(
        err.record().contains("E_MUTATION_REJECTED"),
        "{}",
        err.record()
    );
}

/// A hyperlink edit dirties **two** parts, and `dirty_parts` says so.
///
/// Every other op in the set dirties one. This is the case that proves
/// `dirty_parts` is derived from what was actually declared rather than
/// assumed to be the single target part.
#[test]
fn a_hyperlink_edit_reports_both_the_slide_and_its_rels_as_dirty() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{hex}:p0:r0","url":"https://example.com"}}}}]}}"#
        ))
        .expect("setting a link");
    assert!(result.contains("/ppt/slides/slide1.xml"), "{result}");
    assert!(
        result.contains("/ppt/slides/_rels/slide1.xml.rels"),
        "the rels part must appear in dirty_parts: {result}"
    );
}

/// **The group/ungroup trap is closed, end to end through the grammar.**
///
/// Reproduces the exact sequence that exposed it: `add_title` makes a
/// placeholder that inherits its position from the layout, so it has no
/// `a:xfrm` of its own. Grouping it used to succeed and yield a group no
/// op could ungroup. Now the group is refused, the refusal names the
/// fix, and nothing is applied.
#[test]
fn grouping_a_placeholder_is_refused_rather_than_trapping_it() {
    let mut engine = open_real_fixture("one-title.pptx");
    let placeholder = one_title_shape().to_hex(); // a title placeholder, no a:xfrm

    let result = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100}}}]}"#,
        )
        .expect("a positioned partner shape");
    let partner = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created id")
        .to_string();
    let before = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");

    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{placeholder}","{partner}"]}}}}]}}"#
        ))
        .expect_err("grouping a position-less placeholder must be refused");
    let record = err.record();
    assert!(record.contains("E_MUTATION_REJECTED"), "{record}");
    assert!(
        record.contains("set_shape_transform"),
        "the refusal must name the way out: {record}"
    );
    assert_eq!(
        engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view"),
        before,
        "nothing may be applied"
    );

    // The way out works: give the placeholder a position, and the same
    // group now succeeds -- and, crucially, can be taken apart again.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{placeholder}","off_emu":{{"x":500,"y":500}},"ext_emu":{{"cx":900,"cy":300}}}}}}]}}"#
        ))
        .expect("giving the placeholder an explicit position");
    let grouped = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{placeholder}","{partner}"]}}}}]}}"#
        ))
        .expect("the same group, now that both members are positioned");
    let group_id = grouped
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created group id")
        .to_string();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"ungroup_shapes":{{"target":"{group_id}"}}}}]}}"#
        ))
        .expect("a group this op built must be dissolvable -- the symmetry the fix restores");
}

/// `add_slide` reports the new slide's id AND its index, and lists the
/// ADDED parts in `dirty_parts` -- the arm `dirty_parts_since` needed
/// once an op could change the part set.
#[test]
fn add_slide_reports_its_index_and_lists_the_parts_it_added() {
    let mut engine = open_real_fixture("one-title.pptx");
    let before = engine.slide_count();

    let result = engine
        .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
        .expect("add_slide");
    assert_eq!(engine.slide_count(), before + 1);
    assert!(
        result.contains(&format!(r#""slide":{before}"#)),
        "the new slide's 0-based index: {result}"
    );
    assert!(
        result.contains("/ppt/slides/slide2.xml"),
        "an ADDED part must appear in dirty_parts, not only touched ones: {result}"
    );

    // The reported index really addresses the new slide: a shape added
    // there lands on it and nowhere else.
    let placed = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"add_shape":{{"slide":{before},"kind":"ellipse","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":10,"cy":10}}}}}}]}}"#
        ))
        .expect("a shape on the new slide");
    let id = placed
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created id")
        .to_string();
    let new_slide = engine
        .model_view(&format!(r#"{{"kind":"slide","index":{before}}}"#))
        .expect("the new slide's view");
    assert!(new_slide.contains(&id), "{new_slide}");
}

/// A group whose members sit on two different slides is refused in the
/// pre-pass: the write primitive takes one part, so such a group has no
/// meaning, and applying it would have grouped only the first slide's
/// members.
#[test]
fn a_group_spanning_two_slides_is_refused_before_anything_applies() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let mut ids = Vec::new();
    for slide in 0..2 {
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":10,"cy":10}}}}}}]}}"#
            ))
            .expect("a shape on each slide");
        ids.push(
            result
                .split_once(r#""created":""#)
                .and_then(|(_, rest)| rest.split('"').next())
                .expect("a created id")
                .to_string(),
        );
    }
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
            ids[0], ids[1]
        ))
        .expect_err("a cross-slide group must be refused");
    assert!(err.record().contains("same slide"), "{}", err.record());
}

/// **Every run is styleable, including the ones this engine created.**
///
/// This test used to assert the opposite for four of its five rows, and
/// the history is worth keeping: runs synthesized by `add_shape`,
/// `add_title`, `insert_paragraph` and `insert_run` carried no `a:rPr`,
/// and the run-level mutate primitives need one to write into — so text
/// this engine created could be re-typed but never formatted or linked.
/// `emit::synthesize_new_run_xml` and its three siblings now emit an
/// empty `<a:rPr/>`, which is schema-legal, means exactly what its
/// absence meant (inherit everything), and can be edited.
///
/// Kept as a five-row sweep rather than a single case because the
/// property is about *every* way a run can come into existence, and a
/// future fifth way that forgot the `a:rPr` would otherwise reintroduce
/// the split silently.
#[test]
fn every_run_can_be_styled_including_ones_this_engine_created() {
    fn styleable(engine: &mut Engine, target: &str) -> Result<(), String> {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_style":{{"target":"{target}","bold":true}}}}]}}"#
            ))
            .map(|_| ())
            .map_err(|e| e.record().to_string())
    }
    fn linkable(engine: &mut Engine, target: &str) -> Result<(), String> {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_hyperlink":{{"target":"{target}","url":"https://example.com"}}}}]}}"#
            ))
            .map(|_| ())
            .map_err(|e| e.record().to_string())
    }
    fn created(result: &str) -> String {
        result
            .split_once(r#""created":""#)
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("a created id")
            .to_string()
    }

    // Row 1: a run authored outside this engine.
    let mut engine = open_real_fixture("one-title.pptx");
    let authored = one_title_shape().to_hex();
    styleable(&mut engine, &format!("{authored}:p0:r0")).expect("authored run: style");
    linkable(&mut engine, &format!("{authored}:p0:r0")).expect("authored run: link");

    // Row 2: add_shape's initial text.
    let mut engine = open_real_fixture("one-title.pptx");
    let r = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100},"text":"hi"}}]}"#,
        )
        .expect("add_shape");
    let id = created(&r);
    styleable(&mut engine, &format!("{id}:p0:r0")).expect("add_shape run: style");
    linkable(&mut engine, &format!("{id}:p0:r0")).expect("add_shape run: link");

    // Row 3: add_title's run.
    let mut engine = open_real_fixture("one-title.pptx");
    let r = engine
        .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
        .expect("add_slide");
    let slide: u32 = r
        .split_once(r#""slide":"#)
        .and_then(|(_, rest)| rest.split(&[',', '}'][..]).next())
        .and_then(|n| n.trim().parse().ok())
        .expect("a slide index");
    let r = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"add_title":{{"slide":{slide},"text":"T"}}}}]}}"#
        ))
        .expect("add_title");
    let id = created(&r);
    styleable(&mut engine, &format!("{id}:p0:r0")).expect("add_title run: style");

    // Row 4: insert_run's run.
    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"insert_run":{{"target":"{authored}:p0","at":1,"text":"x"}}}}]}}"#
        ))
        .expect("insert_run");
    styleable(&mut engine, &format!("{authored}:p0:r1")).expect("insert_run run: style");
    linkable(&mut engine, &format!("{authored}:p0:r1")).expect("insert_run run: link");

    // Row 5: insert_paragraph's run.
    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"insert_paragraph":{{"target":"{authored}","at":1,"text":"y"}}}}]}}"#
        ))
        .expect("insert_paragraph");
    styleable(&mut engine, &format!("{authored}:p1:r0")).expect("insert_paragraph run: style");

    // And the style really landed, rather than being accepted and
    // dropped: read the last one back.
    let text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{authored}"}}"#))
        .expect("a text view");
    let second = text
        .split(r#""key":""#)
        .nth(2)
        .expect("a second paragraph's run");
    assert!(
        second.contains(r#""b":true"#),
        "the bold must be readable back on the created run: {second}"
    );
}
