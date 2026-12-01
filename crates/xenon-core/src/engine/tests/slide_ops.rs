//! Slide-level ops: background, size, show, name, and the slide view.

use super::*;

/// **A slide's own background survives every kind of shape edit.**
///
/// It did not. `p:bg` was promoted out of `p:cSld`'s unknown-children
/// bag into a typed slot so `set_slide_background` could rewrite it,
/// and every OTHER emitter that rebuilds `p:cSld` -- eight of them,
/// the plain shape-edit path among them -- kept rebuilding it from
/// the spTree plus the bag, and so dropped the background. Change
/// one word of text on a slide with its own background and the
/// background was gone, with the op reporting success.
///
/// One op from each of those paths, each sent in the SAME
/// transaction as the background it must not destroy.
#[test]
fn a_slide_background_survives_every_kind_of_shape_edit() {
    let shape = "5329802510274a490de252469825e827";
    let bg = r#"{"set_slide_background":{"slide":0,"fill":{"solid":"0F1A2E"}}}"#;
    let add = r#"{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":100,"y":100},"ext_emu":{"cx":500000,"cy":500000}}}"#;
    for (op, path) in [
        (
            format!(r#"{{"set_run_text":{{"target":"{shape}:p0:r0","text":"x"}}}}"#),
            "shape edit",
        ),
        (
            format!(r#"{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"FF0000"}}}}}}"#),
            "shape fill",
        ),
        (
            format!(r#"{{"set_shape_geometry":{{"target":"{shape}","preset":"ellipse"}}}}"#),
            "geometry",
        ),
        (add.to_string(), "append a shape"),
        (
            format!(r#"{{"delete_shape":{{"target":"{shape}"}}}}"#),
            "delete a shape",
        ),
        (
            format!(r#"{{"duplicate_shape":{{"target":"{shape}"}}}}"#),
            "duplicate",
        ),
        (
            format!(r#"{{"reorder_shape_z":{{"target":"{shape}","direction":"back"}}}}"#),
            "z-order",
        ),
        (
            format!(r#"{{"insert_paragraph":{{"target":"{shape}","at":1,"text":"y"}}}}"#),
            "paragraph insert",
        ),
        (
            format!(r#"{{"insert_run":{{"target":"{shape}:p0","at":1,"text":"z"}}}}"#),
            "run insert",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        engine
            .apply_transaction(&format!(r#"{{"ops":[{bg},{op}]}}"#))
            .unwrap_or_else(|e| panic!("{path}: {op} must apply: {e}"));
        let (bytes, _loss) = engine.serialize().expect("serialize");
        let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
        assert!(
            xml.contains(r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="0F1A2E"/>"#),
            "{path} dropped the slide's own background:\n{xml}"
        );
        // And still first in p:cSld, where CT_CommonSlideData puts it.
        let bg_at = xml.find("<p:bg>").expect("p:bg");
        let tree_at = xml.find("<p:spTree").expect("p:spTree");
        assert!(
            bg_at < tree_at,
            "{path}: p:bg must precede p:spTree:\n{xml}"
        );
    }

    // Grouping and ungrouping rebuild p:cSld too, and need two shapes
    // with positions of their own -- the fixture's title inherits its
    // position from the layout, which the group op rightly refuses.
    let mut engine = open_real_fixture("one-title.pptx");
    let result = engine
        .apply_transaction(&format!(r#"{{"ops":[{bg},{add},{add}]}}"#))
        .expect("setup");
    let ids: Vec<String> = result
        .split("\"created\":\"")
        .skip(1)
        .filter_map(|t| t.get(..32))
        .map(str::to_string)
        .collect();
    assert_eq!(ids.len(), 2, "two shapes created: {result}");
    let grouped = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
            ids[0], ids[1]
        ))
        .expect("group applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(
        part_text(&bytes, "/ppt/slides/slide1.xml").contains("<p:bg>"),
        "grouping dropped the background"
    );
    let group = grouped
        .split("\"created\":\"")
        .nth(1)
        .and_then(|t| t.get(..32))
        .expect("the group's id")
        .to_string();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"ungroup_shapes":{{"target":"{group}"}}}}]}}"#
        ))
        .expect("ungroup applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(
        part_text(&bytes, "/ppt/slides/slide1.xml").contains("<p:bg>"),
        "ungrouping dropped the background"
    );
}

/// **A slide-size preset writes PowerPoint's own pairing, including
/// the case where that pairing is "no type at all".**
///
/// The fixture is already 12192000 x 6858000 with no `@type` --
/// exactly what PowerPoint writes for its default widescreen. So A4
/// first (which must ADD `type="A4"`), then widescreen again (which
/// must REMOVE it). The removal is the half a builder that only ever
/// sets attributes would get wrong, and a stale `type="A4"` on a
/// 13.3-inch-wide deck would be a false claim about the file.
#[test]
fn a_slide_size_preset_writes_powerpoints_own_type_or_none() {
    let mut engine = open_real_fixture("one-title.pptx");

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_size":{"preset":"A4"}}]}"#)
        .expect("A4 applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let pres = part_text(&bytes, "/ppt/presentation.xml");
    assert!(
        pres.contains(r#"<p:sldSz cx="9906000" cy="6858000" type="A4"/>"#),
        "A4 is PowerPoint's own 9906000 x 6858000, typed:\n{pres}"
    );
    assert_eq!(
        engine.slide_size_emu(),
        (9_906_000, 6_858_000),
        "the engine reads it back"
    );

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_size":{"preset":"widescreen"}}]}"#)
        .expect("widescreen applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let pres = part_text(&bytes, "/ppt/presentation.xml");
    // Self-closing preserved, and the type GONE -- the empty-form
    // preservation is why `build_start_tag_with_attrs` exists at
    // all, and the removal is why it is three-state.
    assert!(
        pres.contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#),
        "widescreen writes no type, and the element stays self-closing:\n{pres}"
    );
    assert!(
        !pres.contains("type=\"A4\""),
        "the stale type must not survive:\n{pres}"
    );
}

/// The explicit form, and every way it can be asked wrongly.
#[test]
fn the_slide_size_op_refuses_what_it_cannot_honestly_write() {
    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .apply_transaction(
            r#"{"ops":[{"set_slide_size":{"cx_emu":9144000,"cy_emu":6858000,"type":"letter"}}]}"#,
        )
        .expect("explicit dimensions with a real type apply");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(part_text(&bytes, "/ppt/presentation.xml")
        .contains(r#"<p:sldSz cx="9144000" cy="6858000" type="letter"/>"#));

    for (txn, why) in [
        (
            r#"{"ops":[{"set_slide_size":{"preset":"A4","cx_emu":100}}]}"#,
            "a preset and explicit dimensions together",
        ),
        (r#"{"ops":[{"set_slide_size":{}}]}"#, "neither form"),
        (
            r#"{"ops":[{"set_slide_size":{"cx_emu":9144000}}]}"#,
            "only one of the two dimensions",
        ),
        (
            r#"{"ops":[{"set_slide_size":{"cx_emu":0,"cy_emu":6858000}}]}"#,
            "a deck of no width",
        ),
        (
            r#"{"ops":[{"set_slide_size":{"cx_emu":9144000,"cy_emu":6858000,"type":"square"}}]}"#,
            "a type outside ST_SlideSizeType",
        ),
        (
            r#"{"ops":[{"set_slide_size":{"preset":"postcard"}}]}"#,
            "a preset nobody defined",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(txn).is_err(),
            "{why} must be refused"
        );
    }
}

/// Hide, then show, and nothing else about the slide moves.
#[test]
fn hiding_a_slide_writes_show_and_touches_nothing_else() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let (before, _loss) = engine.serialize().expect("serialize");
    let before_xml = part_text(&before, "/ppt/slides/slide2.xml");

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_hidden":{"slide":1,"hidden":true}}]}"#)
        .expect("hide applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let hidden_xml = part_text(&bytes, "/ppt/slides/slide2.xml");
    assert!(hidden_xml.contains(r#"show="0""#), "{hidden_xml}");
    // The only difference is the one attribute on the root.
    assert_eq!(
        hidden_xml.replacen(r#" show="0""#, "", 1),
        before_xml,
        "hiding a slide must change one attribute and nothing else"
    );
    // And the other slides are untouched.
    assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("show="));

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_hidden":{"slide":1,"hidden":false}}]}"#)
        .expect("show applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(
        part_text(&bytes, "/ppt/slides/slide2.xml").contains(r#"show="1""#),
        "showing writes an explicit 1, not a silence"
    );
}

/// A slide's name, set and then cleared.
#[test]
fn a_slide_name_is_written_on_csld_and_an_empty_one_clears_it() {
    let mut engine = open_real_fixture("three-slides.pptx");
    engine
        .apply_transaction(r#"{"ops":[{"set_slide_name":{"slide":0,"name":"Opening & agenda"}}]}"#)
        .expect("naming applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(
        xml.contains(r#"<p:cSld name="Opening &amp; agenda">"#),
        "the name lands on p:cSld, escaped:\n{xml}"
    );

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_name":{"slide":0,"name":""}}]}"#)
        .expect("an empty name is a real request");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(part_text(&bytes, "/ppt/slides/slide1.xml").contains(r#"<p:cSld name="">"#));
}

/// **What the ops write, the model view reads back.**
///
/// The viewer marks hidden slides in its strip from this report, so
/// the report has to see exactly what `set_slide_hidden` and
/// `set_slide_name` left -- read off the same two elements they
/// write, not cached anywhere in between.
#[test]
fn the_slide_view_reports_what_the_slide_ops_wrote() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let before = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("slide view");
    assert!(before.contains(r#""name":null,"hidden":false"#), "{before}");

    engine
        .apply_transaction(
            r#"{"ops":[
                    {"set_slide_hidden":{"slide":1,"hidden":true}},
                    {"set_slide_name":{"slide":1,"name":"Back-up \"numbers\""}}
                ]}"#,
        )
        .expect("both apply");
    let after = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("slide view");
    // Unescaped by the parser on the way in, re-escaped as JSON on
    // the way out -- one round trip, no double escaping.
    assert!(
        after.contains(r#""name":"Back-up \"numbers\"","hidden":true"#),
        "{after}"
    );
    // And only that slide.
    let other = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("slide view");
    assert!(other.contains(r#""name":null,"hidden":false"#), "{other}");
}

/// A slide index past the end is refused before anything applies.
#[test]
fn the_slide_ops_validate_their_slide_up_front() {
    for txn in [
        r#"{"ops":[{"set_slide_hidden":{"slide":9,"hidden":true}}]}"#,
        r#"{"ops":[{"set_slide_name":{"slide":9,"name":"x"}}]}"#,
    ] {
        let mut engine = open_real_fixture("three-slides.pptx");
        assert!(
            engine.apply_transaction(txn).is_err(),
            "{txn} must be refused"
        );
    }
}

/// Each of the three declares the part it dirtied -- and slide size
/// dirties the PRESENTATION, not a slide.
#[test]
fn the_slide_level_ops_declare_the_part_they_dirty() {
    for (txn, part) in [
        (
            r#"{"ops":[{"set_slide_size":{"preset":"A4"}}]}"#,
            "/ppt/presentation.xml",
        ),
        (
            r#"{"ops":[{"set_slide_hidden":{"slide":0,"hidden":true}}]}"#,
            "/ppt/slides/slide1.xml",
        ),
        (
            r#"{"ops":[{"set_slide_name":{"slide":0,"name":"Intro"}}]}"#,
            "/ppt/slides/slide1.xml",
        ),
    ] {
        let mut engine = open_real_fixture("three-slides.pptx");
        let result = engine.apply_transaction(txn).expect("applies");
        assert!(result.contains(part), "{txn} declared no {part}: {result}");
    }
}
