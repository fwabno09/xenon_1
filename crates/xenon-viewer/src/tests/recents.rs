//! The recent list and its pictures.

use super::*;

/// **Opening a file puts it on the home page, with a picture of its
/// first slide that is the engine's own bytes.**
///
/// The whole chain over a real socket: open, list, the strip's small
/// render of slide 1, and the stored picture -- which must equal that
/// render byte for byte (VV-INV-1: kept, never redrawn).
#[test]
fn an_opened_presentation_is_remembered_with_the_engines_own_picture() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let _recent = RecentDir::new("open");
    let port = start_test_server();

    let (_, empty) = http_call(port, "GET", "/api/recent");
    assert_eq!(
        String::from_utf8_lossy(&empty),
        r#"{"recent_version":"0.1","enabled":true,"entries":[]}"#
    );

    let path = corpus("three-slides.pptx");
    let (code, _) = http_post(port, "/api/open", &path.to_string_lossy());
    assert_eq!(code, 200);

    let (_, listed) = http_call(port, "GET", "/api/recent");
    let listed = String::from_utf8_lossy(&listed).into_owned();
    assert!(listed.contains(r#""name":"three-slides.pptx""#), "{listed}");
    assert!(
        listed.contains(r#""slides":3,"exists":true,"thumb":false"#),
        "{listed}"
    );
    let key = json_field(&listed, "key").expect("a key").to_string();

    // The full-size stage render is not a thumbnail and is not kept.
    let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=1");
    assert_eq!(code, 200);
    let (code, _) = http_call(port, "GET", &format!("/api/recent/thumb?key={key}"));
    assert_eq!(code, 404, "a full-size render must not become the picture");
    // Nor is another slide's.
    let (_, _) = http_call(port, "GET", "/api/slide?n=1&scale=0.28");
    let (code, _) = http_call(port, "GET", &format!("/api/recent/thumb?key={key}"));
    assert_eq!(code, 404, "only the first slide is the file's picture");

    let (code, small) = http_call(port, "GET", "/api/slide?n=0&scale=0.28");
    assert_eq!(code, 200);
    let (code, kept) = http_call(port, "GET", &format!("/api/recent/thumb?key={key}"));
    assert_eq!(code, 200);
    assert_eq!(
        kept, small,
        "the picture is the engine's render, byte for byte"
    );

    let (_, listed) = http_call(port, "GET", "/api/recent");
    assert!(String::from_utf8_lossy(&listed).contains(r#""thumb":true"#));
}

/// **A picture must show the file, not the session.** After an edit the
/// document on screen exists nowhere on disk, so its render must not
/// be kept beside the file's name.
#[test]
fn a_render_made_after_an_edit_is_not_kept_as_the_files_picture() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let _recent = RecentDir::new("edited");
    let port = start_test_server();

    let path = corpus("three-slides.pptx");
    let (code, _) = http_post(port, "/api/open", &path.to_string_lossy());
    assert_eq!(code, 200);
    let (_, listed) = http_call(port, "GET", "/api/recent");
    let key = json_field(&String::from_utf8_lossy(&listed), "key")
        .expect("a key")
        .to_string();

    let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(code, 200);
    let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=0.28");
    assert_eq!(code, 200);
    let (code, _) = http_call(port, "GET", &format!("/api/recent/thumb?key={key}"));
    assert_eq!(
        code, 404,
        "an edited session's render is not the file's picture"
    );
}

/// Removing one entry, clearing the list, and the endpoints refusing
/// anything that is not one of their own keys.
#[test]
fn recent_entries_can_be_removed_and_the_list_cleared() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let _recent = RecentDir::new("remove");
    let port = start_test_server();

    for name in ["three-slides.pptx", "one-title.pptx"] {
        let (code, _) = http_post(port, "/api/open", &corpus(name).to_string_lossy());
        assert_eq!(code, 200, "{name}");
    }
    let (_, listed) = http_call(port, "GET", "/api/recent");
    let listed = String::from_utf8_lossy(&listed).into_owned();
    // Most recent first.
    let first = listed.find("one-title.pptx").expect("one-title");
    let second = listed.find("three-slides.pptx").expect("three-slides");
    assert!(first < second, "{listed}");

    // Not a key: nothing is removed, and no file is touched.
    let (code, after) = http_post(port, "/api/recent/remove", "../../recent.tsv");
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&after).contains("three-slides.pptx"));
    let (code, _) = http_call(port, "GET", "/api/recent/thumb?key=..%2F..%2Frecent.tsv");
    assert_eq!(code, 404);

    let key = json_field(&listed, "key").expect("a key").to_string();
    let (_, after) = http_post(port, "/api/recent/remove", &key);
    let after = String::from_utf8_lossy(&after).into_owned();
    assert!(!after.contains("one-title.pptx"), "{after}");
    assert!(after.contains("three-slides.pptx"), "{after}");

    let (_, cleared) = http_post(port, "/api/recent/clear", "");
    assert_eq!(
        String::from_utf8_lossy(&cleared),
        r#"{"recent_version":"0.1","enabled":true,"entries":[]}"#
    );
    // The presentations themselves were never the list's to touch.
    assert!(corpus("three-slides.pptx").is_file());
}

/// A presentation written by "save a copy" is one this person made
/// here, so it is on the home page too.
#[test]
fn a_saved_copy_is_remembered() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let recent_dir = RecentDir::new("saved");
    let port = start_test_server();

    let (code, _) = http_post(port, "/api/new", "");
    assert_eq!(code, 200);
    let (_, listed) = http_call(port, "GET", "/api/recent");
    assert!(
        String::from_utf8_lossy(&listed).contains(r#""entries":[]"#),
        "a deck that has never been a file is not a recent file"
    );

    let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=0.28");
    assert_eq!(code, 200);
    let (code, _) = http_post(port, "/api/save", "");
    assert_eq!(code, 200);
    let target = recent_dir.0.join("my new deck.pptx");
    let (code, body) = http_post(port, "/api/save/to", &target.to_string_lossy());
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));

    let (_, listed) = http_call(port, "GET", "/api/recent");
    let listed = String::from_utf8_lossy(&listed).into_owned();
    assert!(listed.contains(r#""name":"my new deck.pptx""#), "{listed}");
    assert!(
        listed.contains(r#""slides":1,"exists":true,"thumb":true"#),
        "{listed}"
    );
}
