//! Speaker notes; aligning and distributing shapes.

use super::*;

/// Speaker notes through the grammar: written, reported by the slide
/// view, replaced, and the parts they dirty declared.
#[test]
fn speaker_notes_round_trip_through_the_slide_view() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let before = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("view");
    assert!(before.contains(r#""notes":null"#), "{before}");

    let result = engine
        .apply_transaction(
            r#"{"ops":[{"set_slide_notes":{"slide":1,"text":"Say hello\nThen \"quote\""}}]}"#,
        )
        .expect("notes apply");
    assert!(
        result.contains("/ppt/notesSlides/notesSlide1.xml"),
        "{result}"
    );
    assert!(
        result.contains("/ppt/notesMasters/notesMaster1.xml"),
        "{result}"
    );
    let view = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("view");
    assert!(
        view.contains(r#""notes":"Say hello\nThen \"quote\"""#),
        "{view}"
    );

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_notes":{"slide":1,"text":"Shorter"}}]}"#)
        .expect("replace");
    let view = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("view");
    assert!(view.contains(r#""notes":"Shorter""#), "{view}");
    // Other slides have none.
    let other = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("view");
    assert!(other.contains(r#""notes":null"#), "{other}");
}

/// Align measures the DRAWN box. A 1,000,000-EMU square turned 45
/// degrees is drawn 207,107 EMU wider than its own box on each side,
/// so when lefts are aligned its drawn corner meets the line and its
/// own offset lands 207,107 EMU to the right of it.
#[test]
fn align_measures_what_is_drawn() {
    let (mut engine, ids) = three_arrangeable_shapes();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{}","{}","{}"],"align":"left"}}}}]}}"#,
            ids[0], ids[1], ids[2]
        ))
        .expect("align left");
    let a = off_of(&mut engine, &ids[0]);
    let b = off_of(&mut engine, &ids[1]);
    let c = off_of(&mut engine, &ids[2]);
    assert_eq!(a.0, 500_000, "the leftmost stays");
    assert_eq!(b.0, 500_000);
    // half-diagonal minus half-side: 707,107 - 500,000.
    assert!(
        (c.0 - 707_107).abs() <= 2,
        "rotated square's own left: {c:?}"
    );
    assert_eq!(
        (a.1, b.1),
        (2_000_000, 2_600_000),
        "align left moves nothing vertically"
    );

    // One target aligns to the slide by default.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{}"],"align":"right"}}}}]}}"#,
            ids[1]
        ))
        .expect("align one to the slide");
    let b = off_of(&mut engine, &ids[1]);
    assert_eq!(b.0, 12_192_000 - 2_000_000);
}

/// Distribute uses each shape's OWN box and equal gaps; the outermost
/// two stay put.
#[test]
fn distribute_spaces_own_boxes_evenly() {
    let (mut engine, ids) = three_arrangeable_shapes();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"distribute_shapes":{{"targets":["{}","{}","{}"],"direction":"horizontal"}}}}]}}"#,
            ids[0], ids[1], ids[2]
        ))
        .expect("distribute");
    let a = off_of(&mut engine, &ids[0]);
    let b = off_of(&mut engine, &ids[1]);
    let c = off_of(&mut engine, &ids[2]);
    assert_eq!(a.0, 500_000);
    assert_eq!(c.0, 9_000_000);
    // Span 500,000..10,000,000 holds 4,000,000 of shapes: two gaps of
    // 2,750,000.
    assert_eq!(b.0, 500_000 + 1_000_000 + 2_750_000);
}

/// What arrange cannot honestly do, it refuses, before anything runs.
#[test]
fn arrange_refuses_what_it_cannot_move() {
    let (mut engine, ids) = three_arrangeable_shapes();
    for (txn, code) in [
        (
            format!(
                r#"{{"align_shapes":{{"targets":["{}"],"align":"left","relative_to":"shapes"}}}}"#,
                ids[0]
            ),
            "E_MUTATION_REJECTED",
        ),
        (
            format!(
                r#"{{"distribute_shapes":{{"targets":["{}","{}"],"direction":"vertical","relative_to":"shapes"}}}}"#,
                ids[0], ids[1]
            ),
            "E_MUTATION_REJECTED",
        ),
        (
            format!(
                r#"{{"align_shapes":{{"targets":["{}","{}"],"align":"diagonal"}}}}"#,
                ids[0], ids[1]
            ),
            "E_INVALID_ARG",
        ),
        (
            format!(
                r#"{{"distribute_shapes":{{"targets":["{}","{}","{}"],"direction":"sideways"}}}}"#,
                ids[0], ids[1], ids[2]
            ),
            "E_INVALID_ARG",
        ),
    ] {
        let err = engine
            .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
            .expect_err(&txn);
        assert_eq!(err.name(), code, "{txn}: {err}");
    }

    // A shape inside a group is refused with the reason.
    let group = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
            ids[0], ids[1]
        ))
        .expect("group");
    assert!(group.contains("created"), "{group}");
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{}","{}"],"align":"top"}}}}]}}"#,
            ids[0], ids[2]
        ))
        .expect_err("a grouped shape");
    assert!(err.to_string().contains("inside a group"), "{err}");
}

/// **A picture lines up like any other shape.** Align and Distribute
/// refused any selection with a picture in it -- left over from when a
/// picture could not be moved at all -- so on a deck of pictures and
/// captions Align simply did nothing. A picture is moved by the same
/// `set_shape_transform` a shape is, and is aligned and distributed with
/// them.
#[test]
fn pictures_are_aligned_and_distributed_with_shapes() {
    let (mut engine, ids) = three_arrangeable_shapes();
    let added = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"add_picture":{{"slide":0,"off_emu":{{"x":4000000,"y":300000}},"ext_emu":{{"cx":600000,"cy":400000}},"format":"png","image_base64":"{}"}}}}]}}"#,
            tiny_png_base64()
        ))
        .expect("a picture added");
    let picture = added
        .split(r#""created":""#)
        .nth(1)
        .and_then(|tail| tail.split('"').next())
        .expect("its id")
        .to_string();

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{}","{}"],"align":"left"}}}}]}}"#,
            ids[0], picture
        ))
        .expect("a shape and a picture align");
    assert_eq!(
        off_of(&mut engine, &picture),
        (500_000, 300_000),
        "to the shape's left edge, and nowhere else"
    );

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"align_shapes":{{"targets":["{picture}"],"align":"top"}}}}]}}"#
        ))
        .expect("a picture aligns to the slide");
    assert_eq!(off_of(&mut engine, &picture).1, 0);

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"distribute_shapes":{{"targets":["{}","{}","{}"],"direction":"horizontal"}}}}]}}"#,
            ids[0], ids[1], picture
        ))
        .expect("a picture is spaced out with shapes");
}
