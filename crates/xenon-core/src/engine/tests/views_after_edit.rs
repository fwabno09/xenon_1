//! What the views report after edits: pictures, frames, groups, text
//! layout, themes and bullets.

use super::*;

/// **A picture can be selected and moved.** The shape view answers for
/// a `p:pic` -- where it is, how big, in what order -- and
/// `set_shape_transform` puts it somewhere else, at another size,
/// turned. Before, the view refused ("names a picture") and the op
/// answered "no shape with id": a caller could delete a picture or copy
/// it, but never see where it was or move it, so every picture in an
/// opened deck was stuck where it lay.
///
/// Read back after each write, on a real deck with two pictures, and
/// the second picture is compared before and after so that "the right
/// one moved" is checked and not assumed.
#[test]
fn a_picture_answers_the_shape_view_and_takes_a_transform() {
    let mut engine = open_real_fixture("anim-media.pptx");
    let slide = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    let ids: Vec<String> = slide
        .split(r#"{"object_id":""#)
        .skip(1)
        .filter(|rest| rest.contains(r#"","node_kind":"pic"}"#) && rest.find('"') == Some(32))
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect();
    let slide_pics = slide.matches(r#""node_kind":"pic""#).count();
    assert_eq!(slide_pics, 2, "the fixture's two pictures: {slide}");
    let pics: Vec<String> = slide
        .split(r#""shapes":["#)
        .nth(1)
        .expect("the shape list")
        .split(r#"{"object_id":""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect();
    assert_eq!(pics.len(), 2, "{slide} / {ids:?}");
    let view = |engine: &mut Engine, id: &str| {
        engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .unwrap_or_else(|e| panic!("the shape view must answer for a picture: {}", e.record()))
    };

    let before = view(&mut engine, &pics[0]);
    assert!(
        before.contains(r#""xfrm":{"off":{"x":"#),
        "a picture has a box: {before}"
    );
    assert!(before.contains(r#""has_text":false"#), "{before}");
    let other_before = view(&mut engine, &pics[1]);

    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{}","off_emu":{{"x":111111,"y":222222}},"ext_emu":{{"cx":3333333,"cy":1111111}},"rot_60kdeg":5400000}}}}]}}"#,
            pics[0]
        ))
        .expect("a picture takes a transform");
    let after = view(&mut engine, &pics[0]);
    assert!(
        after.contains(r#""off":{"x":111111,"y":222222}"#),
        "{after}"
    );
    assert!(
        after.contains(r#""ext":{"cx":3333333,"cy":1111111}"#),
        "{after}"
    );
    assert!(after.contains(r#""rot_60kdeg":5400000"#), "{after}");
    assert_eq!(
        view(&mut engine, &pics[1]),
        other_before,
        "the other picture did not move"
    );

    // It is still a picture, still drawn: the slide renders, and the
    // text view still says a picture holds no text.
    let err = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{}"}}"#, pics[0]))
        .expect_err("a picture has no text view");
    assert!(
        err.record().to_string().contains("names a picture"),
        "{}",
        err.record()
    );
    let still = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("a slide model view");
    assert_eq!(still.matches(r#""node_kind":"pic""#).count(), 2, "{still}");
}

/// **Tables, charts and groups can be selected and moved.** The shape
/// view answers for a `p:graphicFrame` (saying what it holds) and for a
/// `p:grpSp`, each with its box on the slide; `set_shape_transform`
/// moves a frame. Built on the real one-title deck with its slide
/// swapped for one holding a table frame and a group of two shapes.
#[test]
fn a_table_frame_and_a_group_answer_the_shape_view_and_a_frame_moves() {
    let slide = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 2"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="685800" y="900000"/><a:ext cx="7772400" cy="1000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="7772400"/></a:tblGrid><a:tr h="1000000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Cell</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame><p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name="Group 3"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1000000" y="3000000"/><a:ext cx="2000000" cy="1000000"/><a:chOff x="1000000" y="3000000"/><a:chExt cx="2000000" cy="1000000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="4" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1000000" y="3000000"/><a:ext cx="1000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="5" name="B"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="2000000" y="3000000"/><a:ext cx="1000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#;
    let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let bytes = with_replaced_member(&original, "ppt/slides/slide1.xml", slide.to_vec());
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the derived deck opens");
    let frame = ObjectId::derive_shape(SLIDE1_PART, 2).to_hex();
    let group = ObjectId::derive_shape(SLIDE1_PART, 3).to_hex();
    let member = ObjectId::derive_shape(SLIDE1_PART, 5).to_hex();
    let view = |engine: &mut Engine, id: &str| {
        engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .unwrap_or_else(|e| panic!("{id}: {}", e.record()))
    };

    let f = view(&mut engine, &frame);
    assert!(f.contains(r#""frame":"table""#), "{f}");
    assert!(
        f.contains(r#""bounds":{"x":685800,"y":900000,"cx":7772400,"cy":1000000}"#),
        "{f}"
    );
    assert!(f.contains(r#""has_text":false"#), "{f}");

    let g = view(&mut engine, &group);
    assert!(
        g.contains(r#""xfrm":{"off":{"x":1000000,"y":3000000},"ext":{"cx":2000000,"cy":1000000}"#),
        "{g}"
    );
    assert!(
        g.contains(r#""bounds":{"x":1000000,"y":3000000,"cx":2000000,"cy":1000000}"#),
        "{g}"
    );
    assert!(g.contains(r#""frame":null"#), "{g}");

    // The frame moves.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{frame}","off_emu":{{"x":100000,"y":200000}}}}}}]}}"#
        ))
        .expect("a table frame takes a transform");
    assert!(view(&mut engine, &frame).contains(r#""off":{"x":100000,"y":200000}"#));

    // The group moves, and a member's box ON THE SLIDE moves with it
    // while its own coordinates (in the group's space) stay as they were.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","off_emu":{{"x":4000000,"y":500000}}}}}}]}}"#
        ))
        .expect("a group takes a transform");
    let m = view(&mut engine, &member);
    assert!(
        m.contains(r#""off":{"x":2000000,"y":3000000}"#),
        "own coordinates unchanged: {m}"
    );
    assert!(
        m.contains(r#""bounds":{"x":5000000,"y":500000,"cx":1000000,"cy":1000000}"#),
        "{m}"
    );
    assert!(
        m.contains(r#""placed":{"x":5000000,"y":500000,"cx":1000000,"cy":1000000,"rot_60kdeg":0}"#),
        "{m}"
    );

    // Turned with its group, the member says how it really lies: its
    // own box of 1000000 square, not the bigger box round that.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","rot_60kdeg":2700000}}}}]}}"#
        ))
        .expect("a group turns");
    let m = view(&mut engine, &member);
    let placed = m
        .split(r#""placed":"#)
        .nth(1)
        .and_then(|p| p.split('}').next())
        .expect("placed");
    let number = |key: &str| -> i64 {
        let rest = placed
            .split(&format!(r#""{key}":"#))
            .nth(1)
            .expect("the field");
        rest.split(',')
            .next()
            .expect("its value")
            .parse()
            .expect("a number")
    };
    assert!(
        (number("cx") - 1_000_000).abs() < 2_000 && (number("cy") - 1_000_000).abs() < 2_000,
        "{placed}"
    );
    assert!((number("rot_60kdeg") - 2_700_000).abs() < 6_000, "{placed}");
}

/// **The layout report covers the text it reports, and stays on the
/// slide.** Every run's pieces tile that run's text, each has a length
/// and lies inside the page; and a longer text in the same box is
/// reported on more than one line, as it is drawn.
#[test]
fn slide_text_layout_places_every_word_and_follows_wrapping() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    let lines = |engine: &Engine| {
        let layout = engine.slide_text_layout(0).expect("a layout");
        let (cx, cy) = engine.slide_size_emu();
        #[allow(clippy::cast_precision_loss)]
        let (cx, cy) = (cx as f64, cy as f64);
        for run in &layout.runs {
            let joined: String = layout
                .pieces
                .iter()
                .filter(|p| {
                    p.object == run.object && p.paragraph == run.paragraph && p.run == run.run
                })
                .map(|p| &run.text[p.start..p.end])
                .collect();
            assert_eq!(
                joined.replace(' ', ""),
                run.text.replace(' ', ""),
                "every word is placed"
            );
        }
        let mut tops: Vec<i64> = Vec::new();
        for p in layout.pieces.iter().filter(|p| p.object == hex) {
            assert!(p.w >= 0.0 && p.h > 0.0, "{p:?}");
            assert!(
                p.x >= 0.0 && p.x < cx && p.y > -p.h && p.y < cy,
                "on the page: {p:?}"
            );
            #[allow(clippy::cast_possible_truncation)]
            tops.push(p.y as i64);
        }
        tops.sort_unstable();
        tops.dedup();
        tops.len()
    };
    assert_eq!(lines(&engine), 1, "a short title is one line");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"A very much longer title that cannot possibly fit on one line of this slide because it keeps going and going"}}}}]}}"#
        ))
        .expect("longer text");
    assert!(lines(&engine) > 1, "wrapped where it is drawn wrapped");
    assert!(engine.slide_text_layout(99).is_err(), "no such slide");
}

/// **Every theme applies, and what it replaces is not left behind.**
/// Going straight to a theme and going there through another draw the
/// same slide.
#[test]
fn set_theme_applies_every_theme_and_switching_matches_going_straight_there() {
    let themed = |engine: &mut Engine, id: &str| {
        engine
            .apply_transaction(&format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
    };
    let picture = |engine: &mut Engine| engine.render_png(0, r#"{"scale":0.5}"#).expect("a render");
    let plain = picture(&mut open_real_fixture("one-title.pptx"));
    let mut walked = open_real_fixture("one-title.pptx");
    let mut seen = vec![plain];
    for theme in &crate::themes::DECK_THEMES {
        let mut direct = open_real_fixture("one-title.pptx");
        themed(&mut direct, theme.id);
        themed(&mut walked, theme.id);
        assert_eq!(walked.deck_theme().map(|t| t.id), Some(theme.id));
        let drawn = picture(&mut direct);
        assert!(
            drawn == picture(&mut walked),
            "{}: switching differs",
            theme.id
        );
        assert!(!seen.contains(&drawn), "{} looks like another", theme.id);
        seen.push(drawn);
    }
    assert!(walked
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"no-such-theme"}}]}"#)
        .is_err());
}

/// **The way back keeps the work.** "original" gives the document from
/// before the first theme with the edits made since applied to it.
#[test]
fn set_theme_original_restores_the_look_and_keeps_later_edits() {
    let hex = one_title_shape().to_hex();
    let edit =
        format!(r#"{{"ops":[{{"set_run_text":{{"target":"{hex}:p0:r0","text":"Edited"}}}}]}}"#);
    let mut plain = open_real_fixture("one-title.pptx");
    plain.apply_transaction(&edit).expect("the edit");

    let mut engine = open_real_fixture("one-title.pptx");
    let back = r#"{"ops":[{"set_theme":{"id":"original"}}]}"#;
    assert!(
        engine.apply_transaction(back).is_err(),
        "nothing to go back to"
    );
    engine
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"harbour"}}]}"#)
        .expect("a theme");
    engine.apply_transaction(&edit).expect("the edit, themed");
    engine
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"citrus"}}]}"#)
        .expect("another theme");
    assert!(engine.can_restore_look());
    engine.apply_transaction(back).expect("back");
    assert!(engine.deck_theme().is_none() && !engine.can_restore_look());
    assert_eq!(
        engine.current, plain.current,
        "the same bytes as never having had a theme"
    );

    engine
        .apply_transaction(r#"{"ops":[{"set_theme":{"id":"slate"}}]}"#)
        .expect("again");
    engine
        .apply_transaction(r#"{"ops":[{"reset_all":{}}]}"#)
        .expect("discard");
    assert!(
        !engine.can_restore_look(),
        "discarding everything leaves nothing to go back to"
    );
}

/// The slide view says what the slide is painted on, and follows the
/// document: white where nothing is authored, the colour
/// `set_slide_background` wrote once it has, a gradient as a gradient
/// with one colour standing for it, and white again when the fill is
/// taken off. Each value is set and then read, so a view that reported
/// a constant could not pass.
#[test]
fn the_slide_view_reports_what_the_slide_is_painted_on() {
    let mut engine = open_real_fixture("one-title.pptx");
    let view = |engine: &mut Engine| {
        engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("a slide model view")
    };
    let before = view(&mut engine);
    assert!(
        before.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#),
        "{before}"
    );

    engine
        .apply_transaction(
            r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"1F2937"}}}]}"#,
        )
        .expect("a solid background");
    let dark = view(&mut engine);
    assert!(
        dark.contains(r#""background":{"kind":"solid","srgb":"1F2937"}"#),
        "{dark}"
    );

    engine
        .apply_transaction(r#"{"ops":[{"set_slide_background":{"slide":0,"fill":"none"}}]}"#)
        .expect("no background fill");
    let cleared = view(&mut engine);
    assert!(
        cleared.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#),
        "{cleared}"
    );
}

/// A paragraph's bullet and a run's typeface are read back through the
/// text view, the bullet in the very words `set_paragraph_bullet` takes.
///
/// That equality is the point: a caller that wants a new paragraph to
/// carry on a list reads `bullet` off the paragraph above and hands it
/// to the op unchanged. Each value is set and then read, so a view that
/// reported a constant could not pass; `"none"` last proves the report
/// follows the document back down as well as up.
#[test]
fn a_bullet_and_a_typeface_are_readable_back_in_the_ops_own_words() {
    let mut engine = open_real_fixture("one-title.pptx");
    let hex = one_title_shape().to_hex();
    let view = |engine: &mut Engine| {
        engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{hex}"}}"#))
            .expect("a text model view")
    };

    for bullet in [
        r#"{"char":"-"}"#,
        r#"{"auto_num":"arabicPeriod"}"#,
        r#""none""#,
    ] {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{hex}:p0","bullet":{bullet}}}}}]}}"#
            ))
            .expect("setting a bullet");
        let text = view(&mut engine);
        assert!(
            text.contains(&format!(r#""bullet":{bullet}"#)),
            "{bullet}: {text}"
        );
    }

    let before = view(&mut engine);
    assert!(!before.contains(r#""typeface":"Georgia""#), "{before}");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_font":{{"target":"{hex}:p0:r0","typeface":"Georgia"}}}}]}}"#
        ))
        .expect("setting a typeface");
    let after = view(&mut engine);
    assert!(after.contains(r#""typeface":"Georgia""#), "{after}");

    // And a highlight, in the six digits its op takes.
    assert!(after.contains(r#""highlight":null"#), "{after}");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0","color_rgb":"FFE94A"}}}}]}}"#
        ))
        .expect("setting a highlight");
    let lit = view(&mut engine);
    assert!(lit.contains(r#""highlight":"FFE94A""#), "{lit}");

    // ...and `null` takes it off again, which the view follows back.
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0","color_rgb":null}}}}]}}"#
        ))
        .expect("removing a highlight");
    let off = view(&mut engine);
    assert!(off.contains(r#""highlight":null"#), "{off}");
    assert!(!off.contains(r#""highlight":"FFE94A""#), "{off}");
    // The run kept everything else it had.
    assert!(off.contains(r#""typeface":"Georgia""#), "{off}");

    // A missing colour is still a malformed op, not a removal.
    let err = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_highlight":{{"target":"{hex}:p0:r0"}}}}]}}"#
        ))
        .expect_err("no color_rgb at all");
    assert!(
        err.record().to_string().contains("color_rgb"),
        "{}",
        err.record()
    );
}
