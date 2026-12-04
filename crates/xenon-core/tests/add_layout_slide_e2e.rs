//! `add_slide{layout}` end to end, on real checked-in decks: the slide a
//! caller asks for by KIND arrives with that kind's boxes, on a layout the
//! deck keeps.
//!
//! The corpus decks used here have one bare layout and a master with no
//! placeholders, so every kind has to be BUILT -- the harder half of the
//! op. What is proved, each time through a read path that knows nothing
//! about the write: the package re-opens and every slide resolves; the
//! declaration the op recorded covers every byte that moved (IO-A4's own
//! detector, `verify_no_silent_loss`); the boxes are where the layout puts
//! them; nothing is drawn for a box nobody has filled in; and a second
//! slide of the same kind reuses the layout the first one made.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_core::engine::{Blob, Engine};
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real corpus fixture")
}

fn add(layout: &str) -> String {
    format!(r#"{{"ops":[{{"add_slide":{{"layout":"{layout}"}}}}]}}"#)
}

/// The names of the package's parts under `folder`.
fn parts_under(bytes: &[u8], folder: &str) -> Vec<String> {
    let package = Package::open(bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("the edited package re-opens");
    let mut names: Vec<String> = package
        .parts()
        .iter()
        .map(|p| p.name().to_string())
        .filter(|n| n.starts_with(folder) && !n.contains("/_rels/"))
        .collect();
    names.sort();
    names
}

/// The text of one part of the package.
fn part_text(bytes: &[u8], name: &str) -> String {
    let package = Package::open(bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("the edited package re-opens");
    let part = package
        .part(name)
        .unwrap_or_else(|| panic!("no part {name}"));
    String::from_utf8(part.bytes().to_vec()).expect("an XML part is UTF-8")
}

/// The `p:ph` of every placeholder the editor's shape rows report for
/// `slide`, as `type/idx` (either may be `-`).
fn placeholders_on(engine: &mut Engine, slide: u32) -> Vec<String> {
    let rows = engine.slide_shapes_json(slide).expect("the slide's shapes");
    rows.split(r#""placeholder":{"#)
        .skip(1)
        .map(|rest| {
            let body = rest.split('}').next().unwrap_or("");
            let field = |key: &str| {
                body.split(&format!(r#""{key}":"#))
                    .nth(1)
                    .map(|v| {
                        v.split(',')
                            .next()
                            .unwrap_or("")
                            .trim_matches('"')
                            .to_string()
                    })
                    .filter(|v| v != "null")
                    .unwrap_or_else(|| "-".to_string())
            };
            format!("{}/{}", field("type"), field("idx"))
        })
        .collect()
}

/// Every kind, on a deck whose one layout holds no boxes: the slide is
/// appended and carries the kind's placeholders, the deck gains exactly
/// one layout -- or none for a blank slide, which the layout it already
/// has IS -- and the op's own declaration accounts for every byte that
/// changed.
#[test]
fn every_kind_arrives_with_its_boxes_on_a_deck_that_has_no_such_layout() {
    let original = corpus_pptx("three-slides.pptx");
    let layouts_before = parts_under(&original, "/ppt/slideLayouts/").len();
    for (layout, boxes) in [
        ("title", vec!["ctrTitle/-", "subTitle/1"]),
        ("title_text", vec!["title/-", "body/1"]),
        ("two_columns", vec!["title/-", "body/1", "body/2"]),
        ("picture_caption", vec!["title/-", "pic/1", "body/2"]),
        ("blank", vec![]),
    ] {
        let mut engine = open_engine(&original);
        let result = engine.apply_transaction(&add(layout)).expect(layout);
        assert!(result.contains(r#""op":"add_slide""#), "{result}");
        assert!(
            result.contains(r#""slide":3"#),
            "{layout}: the new slide is last: {result}"
        );
        assert_eq!(engine.slide_count(), 4);
        assert_eq!(placeholders_on(&mut engine, 3), boxes, "{layout}");

        let after = engine.document_bytes().to_vec();
        assert_eq!(
            parts_under(&after, "/ppt/slideLayouts/").len(),
            layouts_before + usize::from(layout != "blank"),
            "{layout}: one layout was built, or the deck's empty one was used"
        );
        verify_no_silent_loss(&original, &after, engine.last_changeset())
            .unwrap_or_else(|e| panic!("{layout}: an undeclared change: {e:?}"));
        // Every slide still draws, the new one included.
        for slide in 0..4 {
            engine
                .render_png(slide, "{}")
                .unwrap_or_else(|e| panic!("{layout}: slide {slide} does not draw: {e:?}"));
        }
    }
}

/// The layout a first slide made is the layout a second one uses: found by
/// its type, not built again.
#[test]
fn a_second_slide_of_a_kind_reuses_the_layout_the_first_one_made() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);
    engine.apply_transaction(&add("two_columns")).unwrap();
    let once = engine.document_bytes().to_vec();
    engine.apply_transaction(&add("two_columns")).unwrap();
    let twice = engine.document_bytes().to_vec();

    let layouts = parts_under(&once, "/ppt/slideLayouts/");
    assert_eq!(parts_under(&twice, "/ppt/slideLayouts/"), layouts);
    let built = layouts
        .last()
        .expect("a layout")
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    for slide in ["slide2", "slide3"] {
        let rels = part_text(&twice, &format!("/ppt/slides/_rels/{slide}.xml.rels"));
        assert!(
            rels.contains(&format!("../slideLayouts/{built}")),
            "{slide}: {rels}"
        );
    }
    assert_eq!(
        placeholders_on(&mut engine, 2),
        ["title/-", "body/1", "body/2"]
    );
    verify_no_silent_loss(&original, &twice, engine.last_changeset()).expect("both declared");

    // And a different kind is a different layout, with its own id.
    engine.apply_transaction(&add("title")).unwrap();
    let thrice = engine.document_bytes().to_vec();
    assert_eq!(
        parts_under(&thrice, "/ppt/slideLayouts/").len(),
        layouts.len() + 1
    );
    let master = part_text(&thrice, "/ppt/slideMasters/slideMaster1.xml");
    let mut ids: Vec<&str> = master
        .split("sldLayoutId id=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap_or(""))
        .collect();
    let listed = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        (ids.len(), listed),
        (3, 3),
        "three layouts, three different ids: {master}"
    );
    assert!(ids
        .iter()
        .all(|id| id.parse::<u64>().is_ok_and(|n| n > 2_147_483_648)));
}

/// A box nobody has filled in is not drawn: the picture of a slide of
/// empty placeholders is the picture of an empty slide. Typed into, the
/// box shows its text where the layout puts it.
#[test]
fn empty_boxes_are_not_drawn_and_filled_ones_are() {
    let original = corpus_pptx("one-title.pptx");
    let mut engine = open_engine(&original);
    engine.apply_transaction(&add("blank")).unwrap();
    engine.apply_transaction(&add("title_text")).unwrap();
    let blank = engine.render_png(1, "{}").expect("the blank slide draws");
    let empty = engine
        .render_png(2, "{}")
        .expect("the slide of empty boxes draws");
    assert_eq!(blank, empty, "an empty placeholder leaves no mark");

    let rows = engine.slide_shapes_json(2).unwrap();
    let title = rows
        .split(r#""shapes":[{"object_id":""#)
        .nth(1)
        .map(|rest| rest.split('"').next().unwrap().to_string())
        .expect("the title's id");
    assert!(
        rows.contains(r#""provenance":"layout""#),
        "placed by the layout: {rows}"
    );
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"insert_run":{{"target":"{title}:p0","at":0,"text":"Hello"}}}}]}}"#
        ))
        .expect("typing into the empty title");
    let filled = engine.render_png(2, "{}").expect("the filled slide draws");
    assert_ne!(filled, empty, "the typed title is drawn");
}

/// `near` picks the slide whose master the new slide should match, and is
/// checked like any other slide number; an unknown kind is refused with
/// the list of kinds; and one step back takes the slide AND the layout
/// that was built for it away again.
#[test]
fn bad_requests_are_refused_and_undo_takes_the_layout_back() {
    let original = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&original);

    let far = engine
        .apply_transaction(r#"{"ops":[{"add_slide":{"layout":"title","near":3}}]}"#)
        .expect_err("slide 3 does not exist yet");
    assert!(
        far.record().contains("slide 3 is outside"),
        "{}",
        far.record()
    );
    let unknown = engine
        .apply_transaction(r#"{"ops":[{"add_slide":{"layout":"Title Slide"}}]}"#)
        .expect_err("a layout's display name is not a kind");
    assert!(
        unknown.record().contains("supported_layouts"),
        "{}",
        unknown.record()
    );
    assert!(
        unknown.record().contains("picture_caption"),
        "{}",
        unknown.record()
    );
    let lone = engine
        .apply_transaction(r#"{"ops":[{"add_slide":{"near":0}}]}"#)
        .expect_err("near without layout chooses nothing");
    assert!(lone.record().contains("near"), "{}", lone.record());
    assert_eq!(
        engine.document_bytes(),
        original.as_slice(),
        "nothing was changed"
    );

    engine
        .apply_transaction(r#"{"ops":[{"add_slide":{"layout":"picture_caption","near":0}}]}"#)
        .expect("near an existing slide");
    assert_eq!(engine.slide_count(), 4);
    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .expect("one step back");
    assert_eq!(engine.document_bytes(), original.as_slice());
    assert_eq!(engine.slide_count(), 3);
}

/// With no `layout` the op is the op it has always been: an empty slide on
/// slide 1's layout, and no new layout in the deck.
#[test]
fn without_a_layout_the_op_is_unchanged() {
    let original = corpus_pptx("three-slides.pptx");
    let mut engine = open_engine(&original);
    engine
        .apply_transaction(r#"{"ops":[{"add_slide":{}}]}"#)
        .unwrap();
    let after = engine.document_bytes().to_vec();
    assert_eq!(
        parts_under(&after, "/ppt/slideLayouts/"),
        parts_under(&original, "/ppt/slideLayouts/")
    );
    assert!(placeholders_on(&mut engine, 3).is_empty());
    let mut direct = open_engine(&original);
    direct.add_slide().expect("the primitive itself");
    assert_eq!(direct.document_bytes(), after.as_slice());
}
