//! A slide taken apart for an editor's hand, and a slide as it would be:
//! [`Engine::lift_shapes_png`] and [`Engine::preview_png`].

use super::*;
use xenon_raster::raster::CutOut;

/// A decoded picture: its size and its RGBA pixels.
struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn decode(png_bytes: &[u8]) -> Picture {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut buf).expect("a frame");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    Picture {
        width: info.width,
        height: info.height,
        rgba: buf,
    }
}

/// Lay a cut-out over a picture: where it is clear the picture shows.
fn lay_over(ground: &mut Picture, cut: &CutOut) {
    let top = decode(&cut.png);
    assert_eq!((top.width, top.height), (cut.width, cut.height));
    assert_eq!(
        (cut.full_width, cut.full_height),
        (ground.width, ground.height)
    );
    for y in 0..cut.height {
        for x in 0..cut.width {
            let s = ((y * cut.width + x) * 4) as usize;
            if top.rgba[s + 3] == 0 {
                continue;
            }
            assert_eq!(top.rgba[s + 3], 255, "a cut-out is all or nothing");
            let d = (((cut.y + y) * ground.width + cut.x + x) * 4) as usize;
            ground.rgba[d..d + 4].copy_from_slice(&top.rgba[s..s + 4]);
        }
    }
}

fn differing_pixels(a: &Picture, b: &Picture) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    a.rgba
        .chunks_exact(4)
        .zip(b.rgba.chunks_exact(4))
        .filter(|(p, q)| p != q)
        .count()
}

/// The ids a transaction's result reports as created, in order.
fn created(result: &str) -> Vec<String> {
    result
        .split("\"created\":\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .map(str::to_string)
        .collect()
}

/// A deck whose first slide holds two filled shapes, the second (an
/// ellipse) lying partly over the first (a rectangle); returns their ids.
fn deck_with_two_overlapping_shapes() -> (Engine, String, String) {
    let mut engine = open_real_fixture("three-slides.pptx");
    let added = engine
        .apply_transaction(
            "{\"ops\":[\
             {\"add_shape\":{\"slide\":0,\"kind\":\"rectangle\",\"off_emu\":{\"x\":1000000,\"y\":1000000},\"ext_emu\":{\"cx\":3000000,\"cy\":2000000}}},\
             {\"add_shape\":{\"slide\":0,\"kind\":\"ellipse\",\"off_emu\":{\"x\":3000000,\"y\":2000000},\"ext_emu\":{\"cx\":2500000,\"cy\":2000000}}}]}",
        )
        .expect("two shapes added");
    let ids = created(&added);
    assert_eq!(ids.len(), 2, "{added}");
    engine
        .apply_transaction(&format!(
            "{{\"ops\":[\
             {{\"set_shape_fill\":{{\"target\":\"{}\",\"fill\":{{\"solid\":\"C0392B\"}}}}}},\
             {{\"set_shape_fill\":{{\"target\":\"{}\",\"fill\":{{\"solid\":\"2E86C1\"}}}}}}]}}",
            ids[0], ids[1]
        ))
        .expect("filled");
    (engine, ids[0].clone(), ids[1].clone())
}

#[test]
fn the_layers_laid_back_together_are_the_slide_as_it_is() {
    let (mut engine, rect, _) = deck_with_two_overlapping_shapes();
    let full = engine.render_png(0, "{}").expect("the slide");
    let layers = engine
        .lift_shapes_png(0, "{}", &[&rect], &[], None)
        .expect("lifted");
    let cut = layers
        .lifted
        .as_ref()
        .expect("the rectangle draws something");

    let mut together = decode(&layers.backdrop_png);
    lay_over(&mut together, cut);
    assert_eq!(
        differing_pixels(&together, &decode(&full)),
        0,
        "backdrop + lifted shape = the render, pixel for pixel"
    );
    assert_ne!(
        layers.backdrop_png, full,
        "the backdrop is without the shape"
    );
    assert_eq!(layers.above, None, "nothing was named as lying over it");

    // Where the cut-out is: the rectangle's own box (1,000,000 EMU is
    // 105 px), give or take the pixel of its edge -- less the part the
    // ellipse covers, which is the ellipse's and not the rectangle's.
    assert!(
        (104..=106).contains(&cut.x) && (104..=106).contains(&cut.y),
        "{cut:?}"
    );
    assert!(
        (313..=317).contains(&cut.width),
        "about 3,000,000 EMU wide: {cut:?}"
    );

    // Handing the slide's own render in changes nothing but the cost.
    let again = engine
        .lift_shapes_png(0, "{}", &[&rect], &[], Some(&full))
        .expect("lifted");
    assert_eq!(again, layers);
}

#[test]
fn a_shape_under_another_is_lifted_whole_and_stays_under_it() {
    let (mut engine, rect, ellipse) = deck_with_two_overlapping_shapes();
    let full = decode(&engine.render_png(0, "{}").expect("the slide"));
    let layers = engine
        .lift_shapes_png(0, "{}", &[&rect], &[&ellipse], None)
        .expect("lifted");
    let lifted = layers.lifted.as_ref().expect("the rectangle");
    let above = layers.above.as_ref().expect("the ellipse over it");

    // Whole: the corner the ellipse covers is in the rectangle's layer.
    let whole = decode(&lifted.png);
    let corner = (((lifted.height - 3) * lifted.width + lifted.width - 3) * 4) as usize;
    assert_eq!(
        whole.rgba[corner..corner + 4],
        [0xC0, 0x39, 0x2B, 255],
        "the covered corner is the rectangle's own colour"
    );

    // Back together in order they are the slide, pixel for pixel: the
    // drag begins on exactly the picture that was there before it.
    let mut together = decode(&layers.backdrop_png);
    lay_over(&mut together, lifted);
    lay_over(&mut together, above);
    assert_eq!(differing_pixels(&together, &full), 0);

    // Moved: lay the rectangle somewhere else and the ellipse is whole.
    let mut moved = decode(&layers.backdrop_png);
    lay_over(&mut moved, above);
    let mid =
        (((above.y + above.height / 2) * moved.width + above.x + above.width / 2) * 4) as usize;
    assert_eq!(moved.rgba[mid..mid + 4], [0x2E, 0x86, 0xC1, 255]);
}

#[test]
fn taking_a_slide_apart_changes_nothing_in_the_document() {
    let (mut engine, rect, ellipse) = deck_with_two_overlapping_shapes();
    let before = engine.serialize().expect("serializes").0;
    let changes = engine.last_changeset_json();
    let picture = engine.render_png(0, "{}").expect("the slide");

    engine
        .lift_shapes_png(0, "{}", &[&rect], &[&ellipse], None)
        .expect("lifted");
    engine
        .preview_png(
            &format!("{{\"ops\":[{{\"delete_shape\":{{\"target\":\"{rect}\"}}}}]}}"),
            0,
            "{}",
        )
        .expect("previewed");

    assert_eq!(engine.serialize().expect("serializes").0, before);
    assert_eq!(engine.last_changeset_json(), changes);
    assert_eq!(engine.render_png(0, "{}").expect("the slide"), picture);
    // Two steps were taken (the shapes, their fills) and two can still
    // be taken back: neither call was a step.
    assert!(engine
        .apply_transaction("{\"ops\":[{\"undo\":{}}]}")
        .is_ok());
    assert!(engine
        .apply_transaction("{\"ops\":[{\"undo\":{}}]}")
        .is_ok());
    assert!(!engine.can_undo());
}

#[test]
fn a_lift_refuses_what_is_not_on_the_slide() {
    let (engine, rect, _) = deck_with_two_overlapping_shapes();
    let unknown = engine
        .lift_shapes_png(0, "{}", &["00000000000000000000000000000000"], &[], None)
        .expect_err("no such shape");
    assert!(
        unknown.record().contains("E_UNKNOWN_OBJECT"),
        "{}",
        unknown.record()
    );
    // A shape of another slide is not on this one.
    let elsewhere = engine
        .lift_shapes_png(1, "{}", &[&rect], &[], None)
        .expect_err("not on that slide");
    assert!(elsewhere.record().contains("E_UNKNOWN_OBJECT"));
    let past = engine
        .lift_shapes_png(99, "{}", &[&rect], &[], None)
        .expect_err("no such slide");
    assert!(past.record().contains("E_RANGE"), "{}", past.record());
    assert!(engine
        .lift_shapes_png(0, "{\"scale\":0}", &[&rect], &[], None)
        .is_err());
}

#[test]
fn a_preview_is_the_picture_the_change_would_make() {
    let (mut engine, rect, _) = deck_with_two_overlapping_shapes();
    let txn = format!(
        "{{\"ops\":[{{\"set_shape_transform\":{{\"target\":\"{rect}\",\"off_emu\":{{\"x\":200000,\"y\":300000}}}}}}]}}"
    );
    let before = engine.render_png(0, "{}").expect("the slide");
    let preview = engine.preview_png(&txn, 0, "{}").expect("previewed");
    assert_ne!(preview, before, "the shape is somewhere else in it");
    assert_eq!(engine.render_png(0, "{}").expect("the slide"), before);

    engine.apply_transaction(&txn).expect("applied for real");
    assert_eq!(
        engine.render_png(0, "{}").expect("the slide"),
        preview,
        "the preview was the picture the change made"
    );

    // A change the engine would refuse has no preview, and says why.
    let refused = engine
        .preview_png("{\"ops\":[{\"no_such_op\":{}}]}", 0, "{}")
        .expect_err("refused");
    assert!(refused.record().contains("E_"), "{}", refused.record());
}

/// A job is the call it stands in for, run somewhere else: same bytes.
/// And it is a picture of the document as it was when the job was made,
/// whatever has happened to the document since.
#[test]
fn a_job_draws_what_the_engine_would_have_drawn_when_it_was_made() {
    let (mut engine, rect, ellipse) = deck_with_two_overlapping_shapes();
    let picture = engine.render_png(0, "{}").expect("the slide");
    let small = engine
        .render_png(0, "{\"scale\":0.25}")
        .expect("the slide, small");

    let render = engine.render_job(0, "{}").expect("a job");
    let render_small = engine.render_job(0, "{\"scale\":0.25}").expect("a job");
    let lift = engine
        .lift_job(0, "{}", &[&rect], &[&ellipse])
        .expect("a job");
    let expected = engine
        .lift_shapes_png(0, "{}", &[&rect], &[&ellipse], None)
        .expect("lifted");
    let move_it = format!(
        "{{\"ops\":[{{\"set_shape_transform\":{{\"target\":\"{rect}\",\"off_emu\":{{\"x\":0,\"y\":0}}}}}}]}}"
    );
    let preview = engine.preview_job(&move_it, 0, "{}");

    // The document moves on; the jobs are of the one they were made from.
    engine
        .apply_transaction(&format!(
            "{{\"ops\":[{{\"delete_shape\":{{\"target\":\"{ellipse}\"}}}}]}}"
        ))
        .expect("the ellipse is deleted");
    assert_ne!(engine.render_png(0, "{}").expect("the slide"), picture);

    assert_eq!(render.run().expect("drawn"), picture);
    assert_eq!(render_small.run().expect("drawn"), small);
    assert_eq!(lift.run(None).expect("lifted"), expected);
    // Its pictures drawn one by one and put together are the same layers.
    let together = LiftJob::layers(
        &lift.full().expect("drawn"),
        lift.uncovered().expect("drawn").as_deref(),
        lift.backdrop().expect("drawn"),
    );
    assert_eq!(together, expected);
    // The preview moved the rectangle in a document that still had the
    // ellipse: both are in it.
    let shown = decode(&preview.run().expect("previewed"));
    let was = decode(&picture);
    assert!(differing_pixels(&shown, &was) > 1000, "the rectangle moved");

    // A job is refused where the call would have been.
    let range = engine.render_job(99, "{}").expect_err("no such slide");
    assert_eq!(
        range.record(),
        engine
            .render_png(99, "{}")
            .expect_err("no such slide")
            .record()
    );
    assert!(engine.render_job(0, "{\"scale\":-1}").is_err());
}
