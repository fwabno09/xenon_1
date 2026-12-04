//! The editor's `text_boxes`: where each text box's text sits, and what an
//! empty box's text will look like -- proved by typing.
//!
//! The claim under test is a strong one: what `typed` says about an empty
//! box IS what the `"text"` view says about the same box once a run has
//! been put in it. So every empty box here is read, typed into through
//! the real op, and read again; the two answers must agree field by
//! field. A prompt drawn from `typed` then shows the size, colour and
//! alignment the text will really have.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};

fn open_corpus(name: &str) -> Engine {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"));
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real corpus fixture")
}

/// The JSON value that follows `"key":` in `json`, as text: a string with
/// its quotes, an object or array whole, or a bare word.
fn value_of<'a>(json: &'a str, key: &str) -> &'a str {
    let marker = format!("\"{key}\":");
    let start = json
        .find(&marker)
        .unwrap_or_else(|| panic!("no {marker} in {json}"))
        + marker.len();
    let rest = &json[start..];
    let (mut depth, mut in_string, mut escaped) = (0i32, false, false);
    for (i, c) in rest.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' if depth == 0 => return &rest[..i],
            '}' | ']' => depth -= 1,
            ',' if depth == 0 => return &rest[..i],
            _ => {}
        }
    }
    rest
}

/// The ids of the slide's shapes, in drawing order: the entries of the
/// answer's own list, which alone say how deep in groups a shape sits.
fn shape_ids(rows: &str) -> Vec<String> {
    rows.split("{\"object_id\":\"")
        .skip(1)
        .filter_map(|tail| {
            let (id, rest) = tail.split_once('"')?;
            let (_, rest) = rest.strip_prefix(",\"node_kind\":\"")?.split_once('"')?;
            rest.starts_with(",\"depth\":").then(|| id.to_string())
        })
        .collect()
}

fn text_view(engine: &mut Engine, id: &str) -> String {
    engine
        .model_view(&format!("{{\"kind\":\"text\",\"object_id\":\"{id}\"}}"))
        .expect("the text view")
}

/// Type into every empty box of `slide` and check the `"text"` view then
/// says what `typed` said beforehand. Returns how many boxes were checked.
fn typed_is_what_typing_gives(engine: &mut Engine, slide: u32, what: &str) -> usize {
    let rows = engine.slide_shapes_json(slide).expect("the slide's shapes");
    let boxes = value_of(&rows, "text_boxes").to_string();
    let mut checked = 0;
    for id in shape_ids(&rows) {
        let entry = value_of(&boxes, &id).to_string();
        let typed = value_of(&entry, "typed").to_string();
        assert_ne!(
            typed, "null",
            "{what}: an empty box says how its text will look: {entry}"
        );
        let before = text_view(engine, &id);
        assert!(
            before.contains("\"runs\":[]"),
            "{what}: the box really is empty: {before}"
        );

        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"insert_run":{{"target":"{id}:p0","at":0,"text":"Hello"}}}}]}}"#
            ))
            .unwrap_or_else(|e| panic!("{what}: typing into {id}: {}", e.record()));
        let after = text_view(engine, &id);
        let run = value_of(&after, "runs");
        for (said, got) in [
            (
                value_of(&typed, "align"),
                value_of(value_of(&after, "props"), "align"),
            ),
            (value_of(&typed, "sz_centipt"), value_of(run, "sz_centipt")),
            (value_of(&typed, "color"), value_of(run, "srgb")),
            (value_of(&typed, "typeface"), value_of(run, "typeface")),
            (
                value_of(&typed, "bullet"),
                value_of(&after[after.find("\"runs\"").unwrap()..], "bullet"),
            ),
        ] {
            assert_eq!(said, got, "{what}: {id}\n typed {typed}\n after {after}");
        }
        // Once it has text, the box has nothing more to foretell.
        let rows = engine.slide_shapes_json(slide).unwrap();
        let entry = value_of(value_of(&rows, "text_boxes"), &id).to_string();
        assert_eq!(value_of(&entry, "typed"), "null", "{what}: {entry}");
        checked += 1;
    }
    checked
}

/// On a deck whose master has nothing to inherit from, the layouts the
/// engine builds state their own sizes; on a themed deck the look comes
/// down from the master's text styles. Either way `typed` is what typing
/// gives.
#[test]
fn an_empty_box_says_how_its_text_will_look_and_typing_proves_it() {
    for theme in [None, Some("nightfall"), Some("citrus")] {
        let mut checked = 0;
        for layout in ["title", "title_text", "two_columns", "picture_caption"] {
            let mut engine = open_corpus("three-slides.pptx");
            if let Some(id) = theme {
                engine
                    .apply_transaction(&format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#))
                    .expect("a theme");
            }
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"add_slide":{{"layout":"{layout}"}}}}]}}"#
                ))
                .expect(layout);
            checked += typed_is_what_typing_gives(&mut engine, 3, &format!("{theme:?} {layout}"));
        }
        assert_eq!(checked, 2 + 2 + 3 + 3, "{theme:?}: every box of every kind");
    }
}

/// The look differs between the kinds of box, and follows the theme: the
/// answers are read off the chain, not made up of constants.
#[test]
fn the_look_is_the_boxes_own_and_the_themes() {
    let look = |theme: Option<&str>, layout: &str| {
        let mut engine = open_corpus("three-slides.pptx");
        if let Some(id) = theme {
            engine
                .apply_transaction(&format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#))
                .expect("a theme");
        }
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_slide":{{"layout":"{layout}"}}}}]}}"#
            ))
            .expect("a slide");
        let rows = engine.slide_shapes_json(3).unwrap();
        let boxes = value_of(&rows, "text_boxes").to_string();
        shape_ids(&rows)
            .iter()
            .map(|id| value_of(&boxes, id).to_string())
            .collect::<Vec<String>>()
    };

    // A title slide: the title sits at the bottom of its box, centred and
    // large; the subtitle under it starts at the top, centred and smaller,
    // with no bullet.
    let title = look(None, "title");
    assert_eq!(value_of(&title[0], "anchor"), "\"b\"", "{title:?}");
    assert_eq!(value_of(&title[1], "anchor"), "\"t\"", "{title:?}");
    for entry in &title {
        assert_eq!(value_of(entry, "align"), "\"ctr\"", "{entry}");
        assert_eq!(value_of(entry, "bullet"), "\"none\"", "{entry}");
    }
    let size = |entry: &str| {
        value_of(entry, "sz_centipt")
            .parse::<i32>()
            .expect("a size")
    };
    assert!(size(&title[0]) > size(&title[1]), "{title:?}");

    // Title and text: a left-aligned title, and body text with a bullet.
    let text = look(None, "title_text");
    assert_eq!(value_of(&text[0], "align"), "\"l\"", "{text:?}");
    assert!(value_of(&text[1], "bullet").contains("char"), "{text:?}");
    assert!(size(&text[0]) > size(&text[1]), "{text:?}");
    // A caption beside a picture has none.
    let caption = look(None, "picture_caption");
    assert_eq!(value_of(&caption[2], "bullet"), "\"none\"", "{caption:?}");

    // The theme changes the colour of the title the engine will draw, and
    // `typed` says so before a letter is typed.
    let colour = |theme| value_of(&look(theme, "title_text")[0], "color").to_string();
    let (plain, night, citrus) = (
        colour(None),
        colour(Some("nightfall")),
        colour(Some("citrus")),
    );
    assert_ne!(plain, night);
    assert_ne!(night, citrus);
}

/// A box that has text says where it sits and nothing about typing; a
/// shape with no text body has no entry at all.
#[test]
fn a_box_with_text_says_only_where_the_text_sits() {
    let mut engine = open_corpus("one-title.pptx");
    let rows = engine.slide_shapes_json(0).expect("the first slide");
    let ids = shape_ids(&rows);
    let boxes = value_of(&rows, "text_boxes").to_string();
    assert!(!ids.is_empty(), "{rows}");
    let with_text: Vec<&String> = ids
        .iter()
        .filter(|id| boxes.contains(&format!("\"{id}\":")))
        .collect();
    assert!(
        !with_text.is_empty(),
        "the fixture's title is a text box: {rows}"
    );
    for id in with_text {
        let entry = value_of(&boxes, id);
        assert_eq!(value_of(entry, "typed"), "null", "{entry}");
        assert!(
            ["\"t\"", "\"ctr\"", "\"b\""].contains(&value_of(entry, "anchor")),
            "{entry}"
        );
    }

    // A picture has no text body: no entry.
    engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"line","off_emu":{"x":100000,"y":100000},"ext_emu":{"cx":500000,"cy":0}}}]}"#,
        )
        .expect("a line");
    let rows = engine.slide_shapes_json(0).unwrap();
    let boxes = value_of(&rows, "text_boxes");
    let line = shape_ids(&rows).pop().expect("the line");
    assert!(
        !boxes.contains(&format!("\"{line}\":")),
        "a line holds no text: {rows}"
    );

    // And the anchor follows the op that sets it.
    let title = shape_ids(&rows).remove(0);
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_text_anchor":{{"target":"{title}","anchor":"bottom"}}}}]}}"#
        ))
        .expect("anchor to the bottom");
    let rows = engine.slide_shapes_json(0).unwrap();
    let entry = value_of(value_of(&rows, "text_boxes"), &title).to_string();
    assert_eq!(value_of(&entry, "anchor"), "\"b\"", "{entry}");
}
