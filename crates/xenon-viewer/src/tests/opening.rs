//! The open presentation: opening, creating, closing, and the deck state
//! the page is told.

use super::*;

/// **The server, not the page, knows whether the deck has unsaved
/// edits.** Found the hard way: the browser tab was closed with edits
/// applied and opened again; the document was intact (it lives in this
/// process) but the fresh page believed nothing had changed, so the
/// mark on Save was gone and "go home" would have discarded the edits
/// without asking. `/api/deck` now carries `edited`, and the page takes
/// its `dirty` from that when it loads.
///
/// A second GET stands in for the reopened page: it is a request with
/// no memory of the first, and it is still told `true`.
#[test]
fn deck_state_says_whether_the_deck_has_edits_and_a_reloaded_page_is_still_told() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();

    assert!(
        state().contains(r#""edited":false"#),
        "just opened: {}",
        state()
    );

    let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
    assert!(state().contains(r#""edited":true"#), "{}", state());
    assert!(
        state().contains(r#""edited":true"#),
        "and again, to a page that was not there: {}",
        state()
    );

    // A refused transaction changes nothing, including this.
    let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"no_such_op":{}}]}"#);
    assert_ne!(code, 200);
    assert!(state().contains(r#""edited":true"#), "{}", state());

    // Discarding everything puts the deck back as opened.
    let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"reset_all":{}}]}"#);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
    assert!(state().contains(r#""edited":false"#), "{}", state());

    // The page reads it where it reads everything else about the deck.
    assert!(UI_HTML.contains("dirty = !!state.edited;"));
    assert!(UI_HTML.contains(r#"$("saveTop").classList.toggle("dirty", dirty);"#));
}

/// `/api/new` opens a real, editable deck from the compiled-in template.
///
/// Asserting it returns 200 would prove nothing; this asserts the
/// session that results is a document the engine can render and edit —
/// which is the whole claim the start screen's "Create a presentation"
/// button makes.
///
/// **It starts on a title slide**, not an empty one: a title box and a
/// subtitle box, both empty, which the editor shows as "Click to add
/// title" and "Click to add subtitle". The slide is there when the deck
/// opens, so making it is not an edit: nothing is unsaved, nothing can be
/// undone, and discarding every change brings the same slide back.
#[test]
fn new_deck_opens_on_an_empty_title_slide_it_can_edit() {
    let _guard = lock_globals();
    let port = start_test_server();

    let (code, body) = http_post(port, "/api/new", "");
    let state = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{state}");
    assert!(state.contains(r#""open":true"#), "{state}");
    assert!(
        state.contains(r#""slide_count":1"#),
        "one slide, the title slide: {state}"
    );
    assert!(
        state.contains(UNSAVED_PATH),
        "a deck with no file must say so rather than invent a path: {state}"
    );
    // 16:9, so a new deck does not open at some surprising shape.
    assert!(state.contains(r#""slide_cx_emu":12192000"#), "{state}");
    assert!(state.contains(r#""slide_cy_emu":6858000"#), "{state}");
    for untouched in [
        r#""edited":false"#,
        r#""can_undo":false"#,
        r#""can_redo":false"#,
    ] {
        assert!(state.contains(untouched), "{untouched}: {state}");
    }

    // It renders.
    let (code, png) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "real PNG bytes");

    // Its slide holds the title layout's two boxes, with nothing in them.
    let boxes = || {
        let (code, shapes) = http_call(port, "GET", "/api/shapes?n=0");
        assert_eq!(code, 200);
        String::from_utf8_lossy(&shapes).into_owned()
    };
    let first = boxes();
    assert_eq!(first.matches(r#""placeholder":{"#).count(), 2, "{first}");
    assert!(first.contains(r#""type":"ctrTitle""#), "{first}");
    assert!(first.contains(r#""type":"subTitle""#), "{first}");
    assert!(
        !first.contains(r#""has_text":true"#),
        "nothing typed yet: {first}"
    );
    // And the engine says what typing in each will look like, which is
    // what the editor draws its prompts from.
    assert_eq!(first.matches(r#""typed":{"#).count(), 2, "{first}");

    // It is editable: a shape added to it resolves...
    let (code, result) = http_post(
        port,
        "/api/edit",
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100},"text":"hi"}}]}"#,
    );
    let result = String::from_utf8_lossy(&result).into_owned();
    assert_eq!(code, 200, "a new deck must be editable: {result}");
    assert!(boxes().contains(r#""has_text":true"#));

    // ...and discarding every change is back at the title slide, not at
    // the template's empty one.
    let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"reset_all":{}}]}"#);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
    assert_eq!(boxes(), first);
}

/// **Every kind of slide can be added to a new deck**, each arriving with
/// its layout's boxes empty: what "New slide" offers (`add_slide{layout,
/// near}`) is answered by the template this viewer ships, over the same
/// route the page uses.
#[test]
fn a_new_deck_takes_every_kind_of_slide() {
    let _guard = lock_globals();
    let port = start_test_server();
    assert_eq!(http_post(port, "/api/new", "").0, 200);

    // The kind, and how many boxes its slide arrives with.
    for (at, (kind, boxes)) in [
        ("title", 2),
        ("title_text", 2),
        ("two_columns", 3),
        ("picture_caption", 3),
        ("blank", 0),
    ]
    .into_iter()
    .enumerate()
    {
        let slide = at + 1;
        let (code, result) = http_post(
            port,
            "/api/edit",
            &format!(r#"{{"ops":[{{"add_slide":{{"layout":"{kind}","near":{at}}}}}]}}"#),
        );
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "{kind}: {result}");
        assert!(
            result.contains(&format!(r#""slide":{slide}"#)),
            "{kind} is added at the end: {result}"
        );

        let (code, shapes) = http_call(port, "GET", &format!("/api/shapes?n={slide}"));
        assert_eq!(code, 200);
        let shapes = String::from_utf8_lossy(&shapes).into_owned();
        assert_eq!(
            shapes.matches(r#""placeholder":{"#).count(),
            boxes,
            "{kind}: {shapes}"
        );
        assert!(!shapes.contains(r#""has_text":true"#), "{kind}: {shapes}");
        // An empty box is nothing in the picture, but the slide renders.
        let (code, png) = http_call(port, "GET", &format!("/api/slide?n={slide}&scale=0.5"));
        assert_eq!(code, 200, "{kind}");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{kind}");
    }
}

/// **The template's layout can take a title**, which is the one
/// property that made `one-title.pptx`-minus-its-title the right
/// starting point and `minimal.pptx` the wrong one: `minimal`'s layout
/// carries no placeholders at all, so `add_title` would refuse on every
/// deck a user created here.
#[test]
fn a_new_deck_can_take_a_title() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (code, _) = http_post(port, "/api/new", "");
    assert_eq!(code, 200);

    let (code, result) = http_post(
        port,
        "/api/edit",
        r#"{"ops":[{"add_title":{"slide":0,"text":"First slide"}}]}"#,
    );
    let result = String::from_utf8_lossy(&result).into_owned();
    assert_eq!(
        code, 200,
        "a new deck's layout must support a title: {result}"
    );
    assert!(result.contains(r#""created""#), "{result}");
}

/// Closing really closes: the deck is gone from the server, not just
/// hidden by the page.
///
/// This is the half that makes the start screen honest. If `/api/close`
/// only told the page to show the start screen, a reload would bring
/// the old deck straight back and `/api/slide` would keep serving its
/// pixels to anything that asked.
#[test]
fn closing_drops_the_session_on_the_server() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (code, _) = http_post(port, "/api/new", "");
    assert_eq!(code, 200);

    let (code, body) = http_post(port, "/api/close", "");
    let state = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{state}");
    assert!(state.contains(r#""open":false"#), "{state}");

    // The page would learn the same thing on a reload.
    let (_, body) = http_call(port, "GET", "/api/deck");
    let state = String::from_utf8_lossy(&body).into_owned();
    assert!(
        state.contains(r#""open":false"#),
        "a reload must not resurrect the closed deck: {state}"
    );

    // And the pixels are gone with it.
    let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_ne!(code, 200, "a closed deck must not still serve renders");
}

/// There is a way back to the start screen from an open deck.
///
/// Without one, "create a presentation" is reachable only in a process
/// that was launched with no file and has not opened one yet -- so
/// anyone who ran `xenon-viewer deck.pptx` could never reach it at all.
#[test]
fn an_open_deck_can_return_to_the_start_screen() {
    assert!(
        UI_HTML.contains(r#"id="homeBtn""#),
        "a way back to the start screen"
    );
    assert!(
        UI_HTML.contains("/api/close"),
        "it must really close the deck"
    );
    // Closing discards unsaved edits, so it must not be a single
    // unguarded click when there are any.
    let home = UI_HTML
        .split("async function goHome() {")
        .nth(1)
        .expect("goHome");
    let home = home.split("\n}\n").next().expect("its body");
    assert!(
        home.find("okToLeave()").expect("returning home asks first")
            < home.find("/api/close").expect("and then closes"),
        "returning home with unsaved edits must ask first"
    );
}

#[test]
fn open_deck_reports_the_engines_own_slide_count() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let path = corpus("three-slides.pptx");
    let count = open_deck(&path.to_string_lossy()).expect("a real corpus deck opens");
    assert_eq!(count, 3, "three-slides.pptx really has three slides");

    let state = deck_state_json();
    assert!(state.contains(r#""open":true"#), "state: {state}");
    assert!(state.contains(r#""slide_count":3"#), "state: {state}");
}

/// A path that is not a package must surface as a real error, not a
/// panic and not a silently-empty session.
#[test]
fn open_deck_on_a_missing_file_is_an_error_not_a_panic() {
    let _exclusive = exclusive();
    let err = open_deck("no-such-deck-anywhere.pptx").expect_err("missing file must fail");
    assert!(err.contains("cannot read"), "message: {err}");
}
