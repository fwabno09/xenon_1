//! Finding a presentation: `/api/browse` and which files are offered.

use super::*;

/// `/api/browse` finds the corpus directory's own decks, by name.
///
/// Asserted against a directory this repository owns rather than a
/// machine-specific one, so the test says something on any checkout.
#[test]
fn browse_lists_the_decks_in_a_real_directory() {
    let _guard = lock_globals();
    let port = start_test_server();
    let dir = corpus("three-slides.pptx")
        .parent()
        .expect("the fixture lives in a directory")
        .to_string_lossy()
        .to_string();

    let (code, body) = http_call(
        port,
        "GET",
        &format!("/api/browse?path={}", percent_encode_for_test(&dir)),
    );
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{text}");
    assert!(
        text.contains("three-slides.pptx"),
        "the corpus listing must name the fixture decks: {text}"
    );
    // Every fixture deck sits beside a `.manifest.json`; only the deck
    // may be offered. This is the assertion that would catch an
    // extension check loosened into a substring match.
    assert!(
        !text.contains(".manifest.json"),
        "only .pptx-family files are offered: {text}"
    );
}

/// With no `path`, `/api/browse` answers with starting places only --
/// it does not pick a directory on the caller's behalf.
#[test]
fn browse_with_no_path_offers_roots_and_lists_nothing() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (code, body) = http_call(port, "GET", "/api/browse");
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200);
    assert!(text.contains(r#""roots":["#), "{text}");
    assert!(text.contains(r#""dirs":[],"decks":[]"#), "{text}");
}

/// An unreadable directory is a listing with an `error`, not an HTTP
/// failure: clicking a folder you cannot read is a normal thing to do
/// while browsing, and the picker has to survive it.
#[test]
fn browse_reports_an_unreadable_directory_without_failing_the_request() {
    let _guard = lock_globals();
    let port = start_test_server();
    let (code, body) = http_call(
        port,
        "GET",
        "/api/browse?path=%2Fno%2Fsuch%2Fdirectory%2Fanywhere",
    );
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{text}");
    assert!(text.contains(r#""error":"#), "{text}");
    assert!(text.contains(r#""roots":["#), "roots stay usable: {text}");
}

/// Both verbatim prefixes are stripped, and the UNC one is restored to a
/// spelling that is still a path.
///
/// The UNC case is the one that matters: dropping only `\\\\?\\` from
/// `\\\\?\\UNC\\server\\share` leaves `UNC\\server\\share`, which
/// names nothing, so a network share would dead-end on its first click.
#[test]
fn verbatim_path_prefixes_are_stripped_back_to_a_usable_spelling() {
    assert_eq!(strip_verbatim_prefix(r"\\?\C:\Code"), r"C:\Code");
    assert_eq!(
        strip_verbatim_prefix(r"\\?\UNC\server\share\decks"),
        r"\\server\share\decks"
    );
    // A path that never had a prefix is returned untouched.
    assert_eq!(strip_verbatim_prefix("/home/me/decks"), "/home/me/decks");
    assert_eq!(strip_verbatim_prefix(r"C:\Code"), r"C:\Code");
}

/// Only the four PresentationML extensions are offered, and the check is
/// on the extension rather than on a substring anywhere in the name.
#[test]
fn only_presentationml_extensions_are_offered_as_decks() {
    for yes in [
        "deck.pptx",
        "DECK.PPTX",
        "a.b.pptm",
        "show.ppsx",
        "template.potx",
    ] {
        assert!(is_deck_name(yes), "{yes} must be offered");
    }
    for no in [
        "deck.ppt",
        "notes.txt",
        "pptx",
        ".pptx",
        "pptx.zip",
        "deck.pptx.bak",
    ] {
        assert!(!is_deck_name(no), "{no} must not be offered");
    }
}

/// A file the engine was never going to read is refused in words a
/// person can act on, before anything is read -- and a Google Slides
/// shortcut gets the sentence that says what it actually is.
#[test]
fn files_that_are_not_presentationml_are_refused_in_plain_words() {
    let gslides = unsupported_reason("Quarterly review.gslides").expect("a reason");
    assert!(
        gslides.contains("Google Slides") && gslides.contains("paste the link"),
        "{gslides}"
    );
    assert!(unsupported_reason("OLD.PPT")
        .expect("a reason")
        .contains("before 2007"));
    assert!(unsupported_reason("talk.odp").is_some());
    assert!(unsupported_reason("talk.key").is_some());
    for fine in [
        "deck.pptx",
        "deck.pptm",
        "show.ppsx",
        "template.potx",
        "notes.txt",
        "noextension",
    ] {
        assert_eq!(unsupported_reason(fine), None, "{fine}");
    }
    // Every name the picker offers as a deck is one this does not refuse.
    for ext in DECK_EXTENSIONS {
        assert_eq!(unsupported_reason(&format!("a.{ext}")), None, "{ext}");
    }

    // Refused without touching the disk: this path does not exist, and
    // the answer is still the explanation, not "cannot read".
    let err = open_deck("/no/such/folder/slides.gslides").expect_err("refused");
    assert!(err.contains("Google Slides"), "{err}");
}

/// The picker shows such files, greyed, with the reason -- instead of a
/// folder that looks empty to someone who knows their slides are in it.
#[test]
fn the_picker_lists_unopenable_presentations_with_the_reason() {
    let _guard = lock_globals();
    let dir = std::env::temp_dir().join(format!("xenon-viewer-others-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    for name in ["Plan.gslides", "old.ppt", "real.pptx", "notes.txt"] {
        std::fs::write(dir.join(name), b"x").expect("write");
    }
    let port = start_test_server();
    let encoded: String = dir
        .to_string_lossy()
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect();
    let (code, body) = http_call(port, "GET", &format!("/api/browse?path={encoded}"));
    let text = String::from_utf8_lossy(&body).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 200, "{text}");
    let others = text.split(r#""others":["#).nth(1).expect("an others list");
    assert!(others.contains(r#""name":"old.ppt""#), "{text}");
    assert!(others.contains(r#""name":"Plan.gslides""#), "{text}");
    assert!(others.contains("Google Slides"), "{text}");
    assert!(
        !others.contains("notes.txt") && !others.contains("real.pptx"),
        "{text}"
    );
    let decks = text.split(r#""decks":["#).nth(1).expect("decks");
    assert!(decks
        .split(r#""others""#)
        .next()
        .expect("decks")
        .contains("real.pptx"));
}
