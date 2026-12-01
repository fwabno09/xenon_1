//! Adding, deleting and addressing shapes; the style ops read back.

use super::*;

/// The transaction path and the typed method must be the SAME edit, not
/// merely both "an edit": same output bytes, same ChangeSet. This is
/// what proves the JSON grammar resolved the target to the right
/// `(part, ObjectId)` pair and passed the right indexes through — a
/// dispatch that hit the same primitive with different arguments would
/// still succeed, and would still record a touch, but could not produce
/// byte-identical output.
/// `add_shape` creates a shape the model can then be asked about by the
/// id the transaction reported — the whole point of the `created` field.
///
/// Asserting the id is *echoed* would prove nothing; this asserts it
/// **resolves**, which is what makes the new shape a first-class member
/// of the model rather than bytes that happen to parse.
#[test]
fn add_shape_reports_an_id_that_the_model_can_actually_resolve() {
    let mut engine = open_real_fixture("one-title.pptx");
    let before = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    let shapes_before = before.matches(r#""node_kind""#).count();

    let result = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":100,"y":200},"ext_emu":{"cx":3000,"cy":4000},"text":"made here","name":"Made Here"}}]}"#,
        )
        .expect("a real add_shape on a real fixture");

    let created = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("the add_shape entry must carry a created id")
        .to_string();
    assert_eq!(created.len(), 32, "a canonical ObjectId hex: {created}");

    let after = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    assert_eq!(
        after.matches(r#""node_kind""#).count(),
        shapes_before + 1,
        "exactly one shape was added"
    );
    assert!(after.contains(&created), "the slide must list the new id");

    let shape = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{created}"}}"#))
        .expect("the created shape must answer a shape query");
    assert!(shape.contains(r#""name":"Made Here""#), "{shape}");
    assert!(
        shape.contains(r#""off":{"x":100,"y":200}"#),
        "the spec's own offset, not a default: {shape}"
    );
    assert!(
        shape.contains(r#""ext":{"cx":3000,"cy":4000}"#),
        "the spec's own extent: {shape}"
    );

    let text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{created}"}}"#))
        .expect("the created shape must answer a text query");
    assert!(text.contains("made here"), "{text}");
    assert!(
        text.contains(&format!("{created}:p0:r0")),
        "the new run must be targetable by set_run_text: {text}"
    );
}

/// `delete_shape` removes the node, and `add_shape` + `delete_shape`
/// round-trips the *model* back to where it started.
///
/// The assertion is on the model view, not on document bytes: the two
/// primitives re-serialize the whole package, so byte equality would be
/// asserting something about the ZIP writer rather than about the ops.
/// What must hold is that the document describes the same shapes again.
#[test]
fn add_then_delete_returns_the_slide_to_its_original_shape_set() {
    let mut engine = open_real_fixture("one-title.pptx");
    let before = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");

    let result = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"ellipse","off_emu":{"x":0,"y":0},"ext_emu":{"cx":9000,"cy":9000}}}]}"#,
        )
        .expect("add_shape must succeed");
    let created = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created id")
        .to_string();

    let mid = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    assert_ne!(mid, before, "the add must have changed the slide");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_shape":{{"target":"{created}"}}}}]}}"#
        ))
        .expect("delete_shape must succeed");

    let after = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    assert_eq!(
        after, before,
        "add then delete must leave the model describing the same shapes"
    );
}

/// Both new ops declare what they did. DM-REQ-17 makes extending the
/// ChangeSet mapping a *condition* of growing the op set, so this is the
/// test that condition is held to.
#[test]
fn the_two_new_ops_each_record_exactly_one_content_touch() {
    let mut engine = open_real_fixture("one-title.pptx");

    let result = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":1,"y":2},"ext_emu":{"cx":3,"cy":4}}}]}"#,
        )
        .expect("add_shape must succeed");
    let created = result
        .split_once(r#""created":""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("a created id")
        .to_string();

    let touches = engine.last_changeset().touches();
    assert_eq!(touches.len(), 1, "one touch for one add: {touches:?}");
    assert_eq!(touches[0].part, SLIDE1_PART);
    let path = touches[0]
        .node_path
        .as_deref()
        .expect("the touch must carry a node path");
    assert!(
        path.contains(&created) && path.ends_with('+'),
        "the add's path must name the created id and mark it created: {path}"
    );
    assert!(
        engine.last_changeset().structure().is_empty(),
        "adding a shape adds no package member, so it declares no structural change"
    );

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_shape":{{"target":"{created}"}}}}]}}"#
        ))
        .expect("delete_shape must succeed");

    let touches = engine.last_changeset().touches();
    assert_eq!(touches.len(), 2, "one more touch for the delete");
    let path = touches[1]
        .node_path
        .as_deref()
        .expect("the touch must carry a node path");
    assert!(
        path.contains(&created) && path.ends_with('-'),
        "the delete's path must name the removed id and mark it removed: {path}"
    );
    assert!(
        engine.last_changeset().structure().is_empty(),
        "deleting a shape removes no package member either"
    );
}

/// A slide index outside the deck is refused **before anything is
/// applied**, not discovered mid-list.
///
/// The transaction below has a perfectly good first op. DM-REQ-17's
/// "nothing applied" clause means that op must not land either, and
/// DM-REQ-18's "no partial state is observable" means the document must
/// read exactly as it did before.
#[test]
fn an_out_of_range_slide_is_rejected_with_nothing_applied() {
    let mut engine = open_real_fixture("one-title.pptx");
    let before = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    let bytes_before = engine.document_bytes().to_vec();

    let err = engine
        .apply_transaction(
            r#"{"ops":[
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":5,"cy":5}}},
                    {"add_shape":{"slide":99,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":5,"cy":5}}}
                ]}"#,
        )
        .expect_err("a slide outside the deck must be refused");
    let record = err.record();
    assert!(record.contains("E_MUTATION_REJECTED"), "{record}");
    assert!(record.contains("slide 99"), "{record}");
    assert!(
        record.contains(r#""op_index":1"#),
        "the failing op is named by index: {record}"
    );

    assert_eq!(
        engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view"),
        before,
        "the valid first op must not have landed"
    );
    assert_eq!(
        engine.document_bytes(),
        bytes_before.as_slice(),
        "DM-REQ-18: no partial state observable"
    );
}

/// Deleting a shape really removes it, and the id stops resolving —
/// so a second delete is a clean refusal rather than a panic or a no-op
/// reported as success.
///
/// (This fixture has one plain `p:sp` and nothing else, so it cannot
/// exercise the deletable-but-not-transformable kinds — a `p:pic` or
/// `p:graphicFrame`. `Engine::delete_shape`'s own doc comment states
/// that wider reach; it is the write primitive's, tested in
/// `xenon-model`, and this test deliberately does not claim to cover
/// it.)
#[test]
fn a_deleted_shape_stops_resolving_and_a_second_delete_is_refused() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_shape":{{"target":"{hex}"}}}}]}}"#
        ))
        .expect("a plain shape must be deletable");
    let after = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    assert!(
        after.contains(r#""shapes":[]"#),
        "the slide's only shape is gone: {after}"
    );

    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"delete_shape":{{"target":"{hex}"}}}}]}}"#
        ))
        .expect_err("deleting it twice must be refused");
    assert!(
        err.record().contains("E_MUTATION_REJECTED"),
        "{}",
        err.record()
    );
}

/// `add_shape`'s `slide` and `model_view`'s `{"kind":"slide","index":N}`
/// are the **same identity space** — the claim
/// [`Engine::slide_part_name`]'s doc comment makes, checked rather than
/// asserted.
///
/// Both read `ordered_slide_part_names`, i.e. `p:sldIdLst` presentation
/// order, not the `/ppt/slides/slideN.xml` part-name ordering they
/// happen to coincide with on a freshly-authored deck. This test walks
/// every slide of a multi-slide fixture and requires the shape added at
/// index N to appear in the model view of index N and nowhere else — a
/// naive part-name mapping would pass on slide 0 and this fixture, so
/// the sweep across all three is what gives the test its teeth.
#[test]
fn add_shapes_slide_index_is_model_views_slide_index() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let count = engine.slide_count();
    assert!(count >= 3, "this test needs a multi-slide fixture");

    let mut created: Vec<String> = Vec::new();
    for slide in 0..count {
        let result = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_shape":{{"slide":{slide},"kind":"rectangle","off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":1000,"cy":1000}}}}}}]}}"#
            ))
            .expect("add_shape on every slide must succeed");
        created.push(
            result
                .split_once(r#""created":""#)
                .and_then(|(_, rest)| rest.split('"').next())
                .expect("a created id")
                .to_string(),
        );
    }

    for (slide, id) in created.iter().enumerate() {
        for other in 0..count {
            let view = engine
                .model_view(&format!(r#"{{"kind":"slide","index":{other}}}"#))
                .expect("a slide model view");
            let expected = usize::try_from(other).unwrap_or(usize::MAX) == slide;
            assert_eq!(
                view.contains(id.as_str()),
                expected,
                "the shape added at slide {slide} must appear on slide {other}                      exactly when they are the same slide"
            );
        }
    }
}

/// Every style op is readable back through `model_view` — the property
/// that separates "the transaction was accepted" from "the document
/// changed".
///
/// Each assertion reads the engine's own model rather than the bytes,
/// because that is the surface a caller uses to decide what to do next.
#[test]
fn the_style_ops_are_all_readable_back_through_model_view() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[
                    {{"set_run_style":{{"target":"{hex}:p0:r0","bold":true,"italic":true,"size_centipt":4000,"color_rgb":"CC0000"}}}},
                    {{"set_paragraph_align":{{"target":"{hex}:p0","align":"center"}}}},
                    {{"set_shape_fill":{{"target":"{hex}","fill":{{"solid":"FFE08A"}}}}}}
                ]}}"#
        ))
        .expect("three style ops in one transaction");

    let text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
        .expect("a text model view");
    assert!(text.contains(r#""sz_centipt":4000"#), "{text}");
    assert!(text.contains(r#""b":true"#), "{text}");
    assert!(text.contains(r#""i":true"#), "{text}");
    assert!(text.contains(r#""srgb":"CC0000""#), "{text}");
    // The alignment moved from inherited to authored-here, which is a
    // stronger statement than the value alone: it proves the attribute
    // was written on this paragraph rather than read off the layout.
    assert!(text.contains(r#""align":"ctr""#), "{text}");
    assert!(text.contains(r#""provenance":{"align":"own"}"#), "{text}");

    let shape = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{hex}"}}"#))
        .expect("a shape model view");
    assert!(shape.contains(r#""srgb":"FFE08A""#), "{shape}");
    assert!(shape.contains(r#""provenance":"own""#), "{shape}");
}

/// `align: null` really clears the attribute, and the model view says
/// so by reporting the provenance as inherited again.
///
/// Asserting only that `align` changed value would not distinguish
/// "cleared" from "set to whatever the layout happens to say"; the
/// provenance field is what makes the difference observable.
#[test]
fn a_null_alignment_returns_the_paragraph_to_inheriting_it() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":"right"}}}}]}}"#
        ))
        .expect("setting an alignment");
    let set = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
        .expect("a text model view");
    assert!(set.contains(r#""provenance":{"align":"own"}"#), "{set}");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_paragraph_align":{{"target":"{hex}:p0","align":null}}}}]}}"#
        ))
        .expect("clearing it again");
    let cleared = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
        .expect("a text model view");
    assert!(
        !cleared.contains(r#""provenance":{"align":"own"}"#),
        "the paragraph must no longer author its own alignment: {cleared}"
    );
}
