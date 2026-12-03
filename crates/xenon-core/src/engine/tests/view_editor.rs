//! The editor's one-call answers: a slide with all its shapes, and every
//! slide at once. Each must be `model_view`'s own answers, joined.

use super::*;

/// The text of `"key":<value>` pairs is searched for, not parsed: this
/// workspace has no JSON reader, and the claim under test is precisely
/// that the joined answer CONTAINS the separate answers verbatim.
fn shape_ids_of(slide_view: &str) -> Vec<String> {
    slide_view
        .split("\"object_id\":\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        // The first two ids are the slide's own and its layout's.
        .filter(|id| slide_view.contains(&format!("{{\"object_id\":\"{id}\",\"node_kind\"")))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_slide_and_its_shapes_come_back_as_the_separate_views_joined() {
    let mut checked = 0;
    for fixture in ["one-title.pptx", "ascii-text.pptx", "three-slides.pptx"] {
        checked += joined_matches_separate(fixture);
    }
    assert!(checked > 0, "the fixtures have shapes to check");
}

/// Check every slide of `fixture`; returns how many shapes were compared.
fn joined_matches_separate(fixture: &str) -> usize {
    let mut engine = open_real_fixture(fixture);
    let mut checked = 0;
    for slide in 0..engine.slide_count() {
        let joined = engine
            .slide_shapes_json(slide)
            .expect("a slide in the deck");
        let slide_view = engine
            .model_view(&format!("{{\"kind\":\"slide\",\"index\":{slide}}}"))
            .expect("the slide view");
        assert!(
            joined.starts_with(&format!("{{\"slide\":{slide_view},\"shapes\":[")),
            "the slide's own view leads, byte for byte"
        );
        let ids = shape_ids_of(&slide_view);
        checked += ids.len();
        for id in &ids {
            let shape_view = engine
                .model_view(&format!("{{\"kind\":\"shape\",\"object_id\":\"{id}\"}}"))
                .expect("the shape view");
            assert!(
                joined.contains(&format!(
                    "{{\"object_id\":\"{id}\",\"node_kind\":\"sp\",\"depth\":0,\"shape\":{shape_view}}}"
                )),
                "shape {id} is in the joined answer as its own view"
            );
        }
        assert_eq!(
            joined.matches("\"depth\":").count(),
            ids.len(),
            "one entry per shape, and no other"
        );
    }
    checked
}

#[test]
fn a_group_is_followed_by_its_members_one_level_in() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let slide_view = engine
        .model_view("{\"kind\":\"slide\",\"index\":0}")
        .expect("the slide view");
    let ids = shape_ids_of(&slide_view);
    // The first slide of the fixture holds one shape: add two and group
    // them, so the slide has a group with something in it.
    let added = engine
        .apply_transaction(
            "{\"ops\":[\
             {\"add_shape\":{\"slide\":0,\"kind\":\"rectangle\",\"off_emu\":{\"x\":100000,\"y\":100000},\"ext_emu\":{\"cx\":500000,\"cy\":400000}}},\
             {\"add_shape\":{\"slide\":0,\"kind\":\"ellipse\",\"off_emu\":{\"x\":900000,\"y\":100000},\"ext_emu\":{\"cx\":500000,\"cy\":400000}}}]}",
        )
        .expect("two shapes added");
    let created: Vec<&str> = added
        .split("\"created\":\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .collect();
    assert_eq!(created.len(), 2, "{added}");
    engine
        .apply_transaction(&format!(
            "{{\"ops\":[{{\"group_shapes\":{{\"targets\":[\"{}\",\"{}\"]}}}}]}}",
            created[0], created[1]
        ))
        .expect("grouped");

    let joined = engine.slide_shapes_json(0).expect("the first slide");
    let slide_view = engine
        .model_view("{\"kind\":\"slide\",\"index\":0}")
        .expect("the slide view");
    let (_, list) = joined
        .split_once(&format!("{slide_view},\"shapes\":["))
        .expect("the flattened list follows the slide's view");
    // Each entry of the list opens with its id, kind and depth; the views
    // inside the entries name no kind of their own.
    let rows: Vec<(String, String)> = list
        .split("\"node_kind\":\"")
        .skip(1)
        .filter_map(|tail| {
            let kind = tail.split('"').next()?;
            let depth = tail
                .strip_prefix(&format!("{kind}\",\"depth\":"))?
                .split(',')
                .next()?;
            Some((kind.to_string(), depth.to_string()))
        })
        .collect();
    assert_eq!(
        rows.len(),
        ids.len() + 3,
        "what was there, the group and its two"
    );
    let tail: Vec<(&str, &str)> = rows[rows.len() - 3..]
        .iter()
        .map(|(kind, depth)| (kind.as_str(), depth.as_str()))
        .collect();
    assert_eq!(
        tail,
        vec![("grpSp", "0"), ("sp", "1"), ("sp", "1")],
        "the group, then its two members one level in: {joined}"
    );
}

#[test]
fn a_slide_outside_the_deck_is_refused_as_the_slide_view_refuses_it() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let past = engine.slide_count();
    let refusal = engine.slide_shapes_json(past).expect_err("no such slide");
    let direct = engine
        .model_view(&format!("{{\"kind\":\"slide\",\"index\":{past}}}"))
        .expect_err("no such slide");
    assert_eq!(refusal.record(), direct.record());
}

#[test]
fn every_slide_at_once_is_each_slide_view_in_order() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let all = engine.slides_json();
    let mut expected = String::from("{\"slides\":[");
    for slide in 0..engine.slide_count() {
        if slide > 0 {
            expected.push(',');
        }
        expected.push_str(
            &engine
                .model_view(&format!("{{\"kind\":\"slide\",\"index\":{slide}}}"))
                .expect("the slide view"),
        );
    }
    expected.push_str("]}");
    assert_eq!(all, expected);
}
