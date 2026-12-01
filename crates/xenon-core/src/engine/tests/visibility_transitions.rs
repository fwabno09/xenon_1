//! Hidden shapes, transparency and slide transitions.

use super::*;

/// **A hidden shape is not drawn, and showing it again restores the
/// slide pixel for pixel.** The op writes `hidden="1"`, the shape
/// view reports it, and the renderer drops the shape -- its fill and
/// its text with it.
#[test]
fn a_hidden_shape_is_not_drawn_and_showing_it_restores_the_slide() {
    let shape = "5329802510274a490de252469825e827";
    let mut engine = open_real_fixture("one-title.pptx");
    let before = engine.render_png(0, "{}").expect("render");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_hidden":{{"target":"{shape}","hidden":true}}}}]}}"#
        ))
        .expect("hide applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(
        part_text(&bytes, "/ppt/slides/slide1.xml").contains(r#"hidden="1""#),
        "the op writes PowerPoint's own form"
    );
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{shape}"}}"#))
        .expect("shape view");
    assert!(view.contains(r#""hidden":true"#), "{view}");
    let hidden = engine.render_png(0, "{}").expect("render");
    assert_ne!(hidden, before, "a hidden shape must not be drawn");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_hidden":{{"target":"{shape}","hidden":false}}}}]}}"#
        ))
        .expect("show applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("hidden="));
    assert_eq!(
        engine.render_png(0, "{}").expect("render"),
        before,
        "showing the shape again must restore the slide exactly"
    );
}

/// **A hidden GROUP hides everything in it** -- and the op reaches a
/// group at all, which the identity ops could not before this batch
/// (they were `p:sp`-only, so a picture could not be given alt text
/// either).
#[test]
fn hiding_a_group_hides_everything_in_it() {
    let mut engine = open_real_fixture("one-title.pptx");
    let bare = engine.render_png(0, "{}").expect("render");
    let add = |x: i64| {
        format!(
            r#"{{"add_shape":{{"slide":0,"kind":"rectangle","off_emu":{{"x":{x},"y":3000000}},"ext_emu":{{"cx":1500000,"cy":1000000}}}}}}"#
        )
    };
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{},{}]}}"#,
            add(1_000_000),
            add(4_000_000)
        ))
        .expect("two shapes");
    let ids: Vec<String> = result
        .split("\"created\":\"")
        .skip(1)
        .map(|s| s[..32].to_string())
        .collect();
    assert_eq!(ids.len(), 2, "{result}");
    for id in &ids {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"C0392B"}}}}}}]}}"#
            ))
            .expect("fill");
    }
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
            ids[0], ids[1]
        ))
        .expect("group");
    let group = result
        .split("\"created\":\"")
        .nth(1)
        .map(|s| s[..32].to_string())
        .expect("a group id");
    assert_ne!(engine.render_png(0, "{}").expect("render"), bare);

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_hidden":{{"target":"{group}","hidden":true}}}}]}}"#
        ))
        .expect("a group can be hidden");
    assert_eq!(
        engine.render_png(0, "{}").expect("render"),
        bare,
        "a hidden group must take both of its shapes with it"
    );
}

/// Fill and outline transparency through the grammar: written, drawn,
/// reported by the shape view, and refused for a shape with no solid
/// colour of its own -- before anything in the transaction runs.
#[test]
fn transparency_is_written_drawn_reported_and_refused_where_it_cannot_apply() {
    let shape = "5329802510274a490de252469825e827";
    let mut engine = open_real_fixture("one-title.pptx");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_line":{{"target":"{shape}","color_rgb":"000000","width_emu":76200}}}}]}}"#
        ))
        .expect("a fill and an outline to work with");
    let opaque = engine.render_png(0, "{}").expect("render");

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}},{{"set_shape_line_alpha":{{"target":"{shape}","alpha_pct1000":50000}}}}]}}"#
        ))
        .expect("both apply");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(
        xml.contains(r#"<a:srgbClr val="2F6FED"><a:alpha val="40000"/></a:srgbClr>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>"#),
        "{xml}"
    );
    assert_ne!(engine.render_png(0, "{}").expect("render"), opaque);
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{shape}"}}"#))
        .expect("shape view");
    assert!(
        view.contains(r#""alpha":102"#),
        "40% opacity of 255 is 102: {view}"
    );

    // A shape with no fill of its own, and a value past opaque.
    let mut engine = open_real_fixture("one-title.pptx");
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":50000}}}}]}}"#
        ))
        .expect_err("nothing to make transparent");
    assert_eq!(err.name(), "E_MUTATION_REJECTED", "{err}");
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":100001}}}}]}}"#
        ))
        .expect_err("past opaque");
    assert_eq!(err.name(), "E_RANGE", "{err}");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert!(
        !part_text(&bytes, "/ppt/slides/slide1.xml").contains("2F6FED"),
        "a refused op must refuse its whole transaction, the fill before it included"
    );
}

/// The Transitions tab through the grammar: what is written, what the
/// slide view reads back in the same words, the two ops leaving each
/// other's half alone, and None + default advancing leaving no
/// element at all.
#[test]
fn a_slide_transition_round_trips_through_the_slide_view() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let (pristine, _loss) = engine.serialize().expect("serialize");
    engine
        .apply_transaction(
            r#"{"ops":[
                    {"set_slide_transition":{"slide":1,"effect":"push","direction":"up","speed":"slow"}},
                    {"set_slide_advance":{"slide":1,"after_ms":4000}}
                ]}"#,
        )
        .expect("both apply");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = part_text(&bytes, "/ppt/slides/slide2.xml");
    assert!(
        xml.contains(r#"<p:transition spd="slow" advTm="4000"><p:push dir="u"/></p:transition>"#),
        "{xml}"
    );
    let view = engine
        .model_view(r#"{"kind":"slide","index":1}"#)
        .expect("slide view");
    assert!(
        view.contains(
            r#""transition":{"effect":"push","direction":"up","through_black":false,"speed":"slow","advance_on_click":true,"advance_after_ms":4000}"#
        ),
        "{view}"
    );
    // The other slides are untouched.
    assert!(!part_text(&bytes, "/ppt/slides/slide1.xml").contains("transition"));

    engine
        .apply_transaction(
            r#"{"ops":[
                    {"set_slide_transition":{"slide":1,"effect":"none"}},
                    {"set_slide_advance":{"slide":1,"after_ms":null}}
                ]}"#,
        )
        .expect("clear applies");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    assert_eq!(
        part_text(&bytes, "/ppt/slides/slide2.xml"),
        part_text(&pristine, "/ppt/slides/slide2.xml"),
        "no effect and default advancing is no transition element at all"
    );
}

/// Options are checked against the effect they belong to, and a slide
/// past the end is refused before anything runs.
#[test]
fn the_transition_ops_refuse_what_does_not_apply() {
    for (txn, code) in [
        (
            r#"{"set_slide_transition":{"slide":0,"effect":"fade","direction":"up"}}"#,
            "E_MUTATION_REJECTED",
        ),
        (
            r#"{"set_slide_transition":{"slide":0,"effect":"push","through_black":true}}"#,
            "E_MUTATION_REJECTED",
        ),
        (
            r#"{"set_slide_transition":{"slide":0,"effect":"split","direction":"up"}}"#,
            "E_INVALID_ARG",
        ),
        (
            r#"{"set_slide_transition":{"slide":0,"effect":"vortex"}}"#,
            "E_INVALID_ARG",
        ),
        (
            r#"{"set_slide_transition":{"slide":0,"effect":"fade","speed":"brisk"}}"#,
            "E_INVALID_ARG",
        ),
        (
            r#"{"set_slide_advance":{"slide":0}}"#,
            "E_MUTATION_REJECTED",
        ),
        (
            r#"{"set_slide_advance":{"slide":0,"after_ms":-5}}"#,
            "E_RANGE",
        ),
        // The up-front slide check, shared with every slide op.
        (
            r#"{"set_slide_transition":{"slide":9,"effect":"fade"}}"#,
            "E_MUTATION_REJECTED",
        ),
        (
            r#"{"set_slide_advance":{"slide":9,"on_click":false}}"#,
            "E_MUTATION_REJECTED",
        ),
    ] {
        let mut engine = open_real_fixture("three-slides.pptx");
        let err = engine
            .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
            .expect_err(txn);
        assert_eq!(err.name(), code, "{txn}: {err}");
    }
}

/// Each of the five declares the part it dirtied.
#[test]
fn the_new_ops_declare_the_part_they_dirty() {
    let shape = "5329802510274a490de252469825e827";
    for txn in [
        format!(r#"{{"set_shape_hidden":{{"target":"{shape}","hidden":true}}}}"#),
        format!(
            r#"{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"2F6FED"}}}}}},{{"set_shape_fill_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}}"#
        ),
        format!(
            r#"{{"set_shape_line":{{"target":"{shape}","color_rgb":"000000"}}}},{{"set_shape_line_alpha":{{"target":"{shape}","alpha_pct1000":40000}}}}"#
        ),
        r#"{"set_slide_transition":{"slide":0,"effect":"fade"}}"#.to_string(),
        r#"{"set_slide_advance":{"slide":0,"on_click":false}}"#.to_string(),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        let result = engine
            .apply_transaction(&format!(r#"{{"ops":[{txn}]}}"#))
            .unwrap_or_else(|e| panic!("{txn}: {e}"));
        assert!(
            result.contains("/ppt/slides/slide1.xml"),
            "{txn} declared no dirty part: {result}"
        );
    }
}
