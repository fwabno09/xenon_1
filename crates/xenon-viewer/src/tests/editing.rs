//! Reading and changing the document: `/api/model`, `/api/edit`, and what
//! an edit does to the render cache and the deck state.

use super::*;

/// `/api/model` is a passthrough: the body is `Engine::model_view`'s own
/// string, byte for byte.
#[test]
fn served_model_view_is_the_engines_own_answer_verbatim() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");

    let query = r#"{"kind":"slide","index":0}"#;
    let (code, served) = http_call(
        port,
        "GET",
        &format!("/api/model?q={}", percent_encode_for_test(query)),
    );
    assert_eq!(code, 200);

    let direct = {
        let mut guard = SESSION.lock().expect("session lock");
        let session = guard.as_mut().expect("an open session");
        session
            .engine
            .model_view(query)
            .expect("a slide model view")
    };
    assert_eq!(
        String::from_utf8_lossy(&served),
        direct,
        "the endpoint must not reshape the engine's own JSON"
    );
}

/// **After an edit the page asks twice, not once per shape.**
/// `/api/shapes` is the slide's view with the view of every shape on it,
/// and `/api/slides` every slide's view: each the engine's own joined
/// answer ([`Engine::slide_shapes_json`](xenon_core::engine::Engine::slide_shapes_json),
/// [`Engine::slides_json`](xenon_core::engine::Engine::slides_json)), byte
/// for byte. A slide of thirty shapes used to cost thirty-one requests
/// before the selection could be drawn where a moved shape now was.
#[test]
fn a_slide_and_its_shapes_are_served_as_the_engines_one_answer() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("anim-media.pptx").to_string_lossy()).expect("a deck with pictures");

    let (code, served) = http_call(port, "GET", "/api/shapes?n=0");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&served));
    let (direct, every) = {
        let mut guard = SESSION.lock().expect("session lock");
        let session = guard.as_mut().expect("an open session");
        (
            session
                .engine
                .slide_shapes_json(0)
                .expect("the first slide"),
            session.engine.slides_json(),
        )
    };
    assert_eq!(String::from_utf8_lossy(&served), direct);
    assert!(
        direct
            .matches(r#""node_kind":"pic","depth":0,"shape":{"#)
            .count()
            >= 2,
        "the fixture's pictures are described, each in the one answer: {direct}"
    );

    let (code, served) = http_call(port, "GET", "/api/slides");
    assert_eq!(code, 200);
    assert_eq!(String::from_utf8_lossy(&served), every);

    // A slide that is not there is refused in the engine's own words, and
    // a request that names no slide in the server's.
    let (code, refused) = http_call(port, "GET", "/api/shapes?n=999");
    assert_eq!(code, 400);
    assert!(String::from_utf8_lossy(&refused).contains(r#""name":"E_RANGE""#));
    assert_eq!(http_call(port, "GET", "/api/shapes").0, 400);

    close_session().expect("close");
    assert_eq!(http_call(port, "GET", "/api/shapes?n=0").0, 400);
    assert_eq!(http_call(port, "GET", "/api/slides").0, 400);
}

/// Open the smoke deck and put two filled shapes on its first slide, the
/// way the page makes them; returns their ids.
fn deck_with_two_filled_shapes(port: u16) -> (String, String) {
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("open");
    let (code, added) = http_post(
        port,
        "/api/edit",
        r#"{"ops":[
            {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":1000000,"y":1000000},"ext_emu":{"cx":3000000,"cy":2000000}}},
            {"add_shape":{"slide":0,"kind":"ellipse","off_emu":{"x":3000000,"y":2000000},"ext_emu":{"cx":2500000,"cy":2000000}}}]}"#,
    );
    let added = String::from_utf8_lossy(&added).into_owned();
    assert_eq!(code, 200, "{added}");
    let ids: Vec<&str> = added
        .split(r#""created":""#)
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .collect();
    assert_eq!(ids.len(), 2, "{added}");
    let fills = format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{}","fill":{{"solid":"C0392B"}}}}}},{{"set_shape_fill":{{"target":"{}","fill":{{"solid":"2E86C1"}}}}}}]}}"#,
        ids[0], ids[1]
    );
    assert_eq!(http_post(port, "/api/edit", &fills).0, 200);
    (ids[0].to_owned(), ids[1].to_owned())
}

/// **A shape held under the pointer is the engine's picture of it.**
/// `/api/lift` answers where the layers of a slide taken apart are, and
/// `/api/lift/png` serves each of them: the engine's own
/// [`lift_shapes_png`](xenon_core::engine::Engine::lift_shapes_png), byte
/// for byte. Taking the slide apart does not change the document.
#[test]
fn a_slide_is_taken_apart_into_the_engines_own_layers() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (rect, ellipse) = deck_with_two_filled_shapes(port);
    let deck_before = http_call(port, "GET", "/api/deck").1;
    // The stage's picture, as the page asks for it before anything else.
    let (code, full) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);

    let (code, meta) = http_call(port, "GET", &format!("/api/lift?n=0&ids={rect}"));
    let meta = String::from_utf8_lossy(&meta).into_owned();
    assert_eq!(code, 200, "{meta}");
    let key = json_field(&meta, "key").expect("a key").to_owned();
    assert!(meta.contains(r#""lifted":{"x":"#), "{meta}");
    assert!(
        meta.contains(r#""above":null"#),
        "nothing was named as over it: {meta}"
    );

    let direct = {
        let guard = SESSION.lock().expect("session lock");
        let session = guard.as_ref().expect("an open session");
        session
            .engine
            .lift_shapes_png(0, r#"{"scale":1}"#, &[&rect], &[], Some(&full))
            .expect("lifted")
    };
    let layer = |name: &str| {
        http_call(
            port,
            "GET",
            &format!("/api/lift/png?key={key}&layer={name}"),
        )
    };
    assert_eq!(layer("backdrop"), (200, direct.backdrop_png.clone()));
    assert_eq!(
        layer("lifted"),
        (200, direct.lifted.expect("the shape draws").png)
    );
    assert_eq!(layer("above").0, 404, "an empty layer has no picture");
    assert_eq!(
        http_call(port, "GET", "/api/lift/png?key=0-0-stale-&layer=backdrop").0,
        404,
        "only the answer that is held"
    );

    // With the other shape named as lying over it there are three layers,
    // and the first answer has given way to the second.
    let (code, meta) = http_call(
        port,
        "GET",
        &format!("/api/lift?n=0&ids={rect}&above={ellipse}"),
    );
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&meta).contains(r#""above":{"x":"#));
    assert_eq!(layer("backdrop").0, 404);

    assert_eq!(http_call(port, "GET", "/api/deck").1, deck_before);
    assert_eq!(
        http_call(port, "GET", "/api/slide?n=0&scale=1"),
        (200, full)
    );

    // Only ids reach the engine, and it refuses the ones it does not know.
    assert_eq!(http_call(port, "GET", "/api/lift?n=0").0, 400);
    assert_eq!(http_call(port, "GET", "/api/lift?n=0&ids=not-an-id").0, 400);
    let (code, unknown) = http_call(
        port,
        "GET",
        "/api/lift?n=0&ids=00000000000000000000000000000000",
    );
    assert_eq!(code, 400);
    assert!(String::from_utf8_lossy(&unknown).contains("E_UNKNOWN_OBJECT"));
}

/// The width a PNG says it has (bytes 16..20 of its header).
fn png_width(png: &[u8]) -> u32 {
    u32::from_be_bytes([png[16], png[17], png[18], png[19]])
}

/// **Layers and previews are drawn at the scale asked for.** A slide shown
/// large is shown from a picture with more pixels, and what is laid over
/// it while a shape is held has to be as fine, or the slide would go soft
/// the moment a shape was picked up. `scale` is the engine's own render
/// scale; without it the layers are at the slide's real size, as before.
#[test]
fn layers_and_previews_are_drawn_at_the_scale_asked_for() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (rect, _) = deck_with_two_filled_shapes(port);
    let width_of = |meta: &[u8]| -> u32 {
        let meta = String::from_utf8_lossy(meta).into_owned();
        meta.split("\"width\":")
            .nth(1)
            .and_then(|tail| tail.split(',').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("a width in {meta}"))
    };
    let (code, plain) = http_call(port, "GET", &format!("/api/lift?n=0&ids={rect}"));
    assert_eq!(code, 200);
    let (code, fine) = http_call(port, "GET", &format!("/api/lift?n=0&scale=1.5&ids={rect}"));
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&fine));
    assert_eq!(
        width_of(&fine) * 2,
        width_of(&plain) * 3,
        "half as wide again"
    );
    // The layer is the engine's own at that scale, and the key says which.
    let fine = String::from_utf8_lossy(&fine).into_owned();
    let key = json_field(&fine, "key").expect("a key").to_owned();
    assert!(key.contains("-1.5-"), "{key}");
    let (code, backdrop) = http_call(
        port,
        "GET",
        &format!("/api/lift/png?key={key}&layer=backdrop"),
    );
    assert_eq!(code, 200);
    assert_eq!(png_width(&backdrop), width_of(fine.as_bytes()));

    let txn = format!(
        r#"{{"ops":[{{"set_shape_transform":{{"target":"{rect}","off_emu":{{"x":0,"y":0}}}}}}]}}"#
    );
    let (_, one) = http_post(port, "/api/preview?n=0", &txn);
    let (code, two) = http_post(port, "/api/preview?n=0&scale=2", &txn);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&two));
    assert_eq!(png_width(&two), png_width(&one) * 2);

    // A scale that is not one is refused before anything is drawn.
    for bad in ["0", "-1", "9", "big", "NaN"] {
        assert_eq!(
            http_call(
                port,
                "GET",
                &format!("/api/lift?n=0&scale={bad}&ids={rect}")
            )
            .0,
            400,
            "scale={bad}"
        );
        assert_eq!(
            http_post(port, &format!("/api/preview?n=0&scale={bad}"), &txn).0,
            400,
            "scale={bad}"
        );
    }
}

/// **A preview is a picture of a change, not the change.** `/api/preview`
/// is the slide as a transaction would leave it
/// ([`Engine::preview_png`](xenon_core::engine::Engine::preview_png)),
/// and the document is afterwards exactly as it was: same picture, same
/// account of itself, nothing to take back that was not there before.
#[test]
fn a_change_is_previewed_without_being_made() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (rect, _) = deck_with_two_filled_shapes(port);
    let deck_before = http_call(port, "GET", "/api/deck").1;
    let (_, full) = http_call(port, "GET", "/api/slide?n=0&scale=1");

    let txn = format!(
        r#"{{"ops":[{{"set_shape_transform":{{"target":"{rect}","off_emu":{{"x":0,"y":0}}}}}}]}}"#
    );
    let (code, preview) = http_post(port, "/api/preview?n=0", &txn);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&preview));
    assert_ne!(preview, full, "the shape is somewhere else in it");
    assert_eq!(
        http_call(port, "GET", "/api/slide?n=0&scale=1"),
        (200, full),
        "the slide itself is as it was"
    );
    assert_eq!(
        http_call(port, "GET", "/api/deck").1,
        deck_before,
        "the deck says of itself what it said before"
    );
    // Made for real, the change gives the picture the preview showed.
    assert_eq!(http_post(port, "/api/edit", &txn).0, 200);
    assert_eq!(
        http_call(port, "GET", "/api/slide?n=0&scale=1"),
        (200, preview)
    );

    let (code, refused) = http_post(port, "/api/preview?n=0", r#"{"ops":[{"no_such_op":{}}]}"#);
    assert_eq!(code, 400);
    assert!(String::from_utf8_lossy(&refused).contains("error_version"));
    assert_eq!(
        http_post(port, "/api/preview", &txn).0,
        400,
        "no slide named"
    );
}

/// A query the engine refuses comes back as the engine's own `error-0.1`
/// record, not a viewer paraphrase.
#[test]
fn a_refused_model_query_forwards_the_engines_own_error_record() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");

    let (code, body) = http_call(
        port,
        "GET",
        &format!(
            "/api/model?q={}",
            percent_encode_for_test(r#"{"kind":"not-a-real-kind"}"#)
        ),
    );
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 400, "{text}");
    assert!(text.contains(r#""error_version""#), "{text}");
    assert!(text.contains("E_"), "the real E_* code survives: {text}");
}

/// The load-bearing correctness property of the editing surface: a
/// successful transaction must invalidate every cached render.
///
/// Without it the page would keep being served a PNG of the document as
/// it was before the edit -- the exact staleness the cache's generation
/// counter exists to prevent, and one that would look like "the edit did
/// nothing" rather than like a caching bug.
#[test]
fn an_applied_transaction_invalidates_every_cached_render() {
    let _guard = lock_globals();
    let port = start_test_server();
    // `one-title`, not `three-slides`: the latter's first slide has an
    // empty shape tree, so there would be nothing to aim a transaction
    // at and the test would prove nothing about mutation.
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");

    // Warm the cache, and keep the bytes to compare against.
    let (code, before) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);
    let generation_before = RENDER_CACHE
        .lock()
        .expect("cache lock")
        .as_ref()
        .map(|c| c.generation)
        .expect("a cache after a render");
    assert!(
        RENDER_CACHE
            .lock()
            .expect("cache lock")
            .as_ref()
            .is_some_and(|c| !c.entries.is_empty()),
        "the render must have been cached for this test to mean anything"
    );

    // A real edit through the real grammar, aimed at a real shape.
    let (_, slide) = http_call(
        port,
        "GET",
        &format!(
            "/api/model?q={}",
            percent_encode_for_test(r#"{"kind":"slide","index":0}"#)
        ),
    );
    let shape = first_shape_id(&String::from_utf8_lossy(&slide));
    let txn = format!(
        r#"{{"ops":[{{"set_shape_transform":{{"target":"{shape}","off_emu":{{"x":123456,"y":234567}}}}}}]}}"#
    );
    let (code, result) = http_post(port, "/api/edit", &txn);
    let result = String::from_utf8_lossy(&result).into_owned();
    assert_eq!(code, 200, "{result}");
    assert!(result.contains(r#""applied""#), "{result}");

    // Scoped so the guard is really released before the next request:
    // shadowing it with `cache.as_ref()` and then calling `drop` on the
    // *reference* leaves the mutex held, and the `/api/slide` call below
    // deadlocks against it. (The compiler's `dropping_references` lint
    // caught exactly that here; the block is the fix, not a `let _`.)
    {
        let guard = RENDER_CACHE.lock().expect("cache lock");
        let cache = guard.as_ref().expect("a cache after an edit");
        assert_ne!(
            cache.generation, generation_before,
            "the edit must bump the generation"
        );
        assert!(
            cache.entries.is_empty(),
            "every pre-edit render must have been dropped"
        );
    }

    // And the served picture must actually differ afterwards.
    let (code, after) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);
    assert_ne!(
        before, after,
        "moving a shape must change the rendered slide"
    );
}

/// A refused transaction changes nothing -- neither the document nor the
/// cache. DM-REQ-18's rollback is the engine's; keeping the cache is
/// this crate's half of it, and throwing away still-correct renders on a
/// no-op would be a (harmless but real) lie about what happened.
#[test]
fn a_refused_transaction_leaves_the_render_cache_alone() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);
    let generation_before = RENDER_CACHE
        .lock()
        .expect("cache lock")
        .as_ref()
        .map(|c| c.generation)
        .expect("a cache after a render");

    // A target that parses but resolves to nothing: E_MUTATION_REJECTED.
    let txn = r#"{"ops":[{"set_shape_transform":{"target":"00000000000000000000000000000000","flip_h":true}}]}"#;
    let (code, body) = http_post(port, "/api/edit", txn);
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 400, "{text}");
    assert!(text.contains(r#""error_version""#), "{text}");

    {
        let guard = RENDER_CACHE.lock().expect("cache lock");
        let cache = guard.as_ref().expect("a cache");
        assert_eq!(
            cache.generation, generation_before,
            "a refusal must not bump the generation"
        );
        assert!(
            !cache.entries.is_empty(),
            "a refusal must not throw away correct renders"
        );
    }
}

/// **The regression test for a stale cache that no op could expose
/// until `add_slide` existed.** `/api/deck` must report the slide count
/// the engine holds NOW, not the one it held when the deck was opened.
#[test]
fn deck_state_tracks_the_slide_count_after_a_structural_edit() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");

    let (_, before) = http_call(port, "GET", "/api/deck");
    assert!(
        String::from_utf8_lossy(&before).contains(r#""slide_count":1"#),
        "the fixture opens with one slide"
    );

    let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    let result = String::from_utf8_lossy(&result).into_owned();
    assert_eq!(code, 200, "{result}");
    assert!(
        result.contains(r#""slide":1"#),
        "the new slide's index: {result}"
    );

    let (_, after) = http_call(port, "GET", "/api/deck");
    let after = String::from_utf8_lossy(&after).into_owned();
    assert!(
        after.contains(r#""slide_count":2"#),
        "the page must be told the deck grew, not a count cached at open: {after}"
    );
}
