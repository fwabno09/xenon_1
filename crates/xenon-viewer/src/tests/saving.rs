//! Saving: a copy, a download, over the deck's own file, automatically,
//! and under a new name.

use super::*;

/// Save is one serialize, staged: `/api/save` reports the engine's own
/// loss summary and `/api/save/bytes` hands back the very bytes that
/// summary describes.
#[test]
fn save_stages_one_serialize_and_serves_exactly_those_bytes() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");

    let (code, body) = http_post(port, "/api/save", "");
    let summary = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{summary}");
    assert!(summary.contains(r#""loss":{"#), "{summary}");
    // The engine's own honesty field must survive the envelope.
    assert!(summary.contains(r#""detector":"not-run""#), "{summary}");

    let declared: usize = summary
        .split_once(r#""bytes":"#)
        .and_then(|(_, rest)| rest.split(&[',', '}'][..]).next())
        .and_then(|n| n.trim().parse().ok())
        .expect("a byte count in the save reply");

    let (code, bytes) = http_call(port, "GET", "/api/save/bytes?name=out.pptx");
    assert_eq!(code, 200);
    assert_eq!(
        bytes.len(),
        declared,
        "the download must be what was staged"
    );
    assert_eq!(&bytes[..2], b"PK", "a .pptx is a zip");
}

/// `/api/save/to` never overwrites, and says so with the path named.
#[test]
fn saving_to_an_existing_path_is_refused_rather_than_overwriting() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let (code, _) = http_post(port, "/api/save", "");
    assert_eq!(code, 200);

    // The deck this session opened is the worst thing to clobber, so it
    // is exactly what this test aims at.
    let existing = corpus("three-slides.pptx").to_string_lossy().to_string();
    let before = std::fs::read(&existing).expect("the fixture must be readable");

    let (code, body) = http_post(port, "/api/save/to", &existing);
    let text = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 409, "{text}");
    assert!(text.contains("already exists"), "{text}");
    assert_eq!(
        std::fs::read(&existing).expect("still readable"),
        before,
        "the refusal must leave the file byte-identical"
    );
}

/// A non-ASCII deck name survives the download, and the response is
/// still a single well-formed one.
///
/// Both halves matter. The header-value filter in `http::respond_with`
/// exists so a name carrying CR/LF cannot split the response, and this
/// asserts it still cannot -- but that same filter used to silently eat
/// every non-ASCII character in the filename, so this also asserts the
/// real name is present, percent-encoded, in the `filename*` parameter
/// that RFC 6266 provides for exactly this case.
#[test]
fn a_non_ascii_filename_survives_the_download_without_splitting_the_response() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let (code, _) = http_post(port, "/api/save", "");
    assert_eq!(code, 200);

    // A German umlaut and a CJK character, plus a CRLF injection attempt.
    let requested = "Pr\u{e4}sentation \u{767a}\u{8868}\r\nX-Injected: yes.pptx";
    let (code, head) = http_call_head(
        port,
        &format!(
            "/api/save/bytes?name={}",
            percent_encode_for_test(requested)
        ),
    );
    assert_eq!(code, 200, "{head}");

    // The security property is that the injected text is *not a
    // header line*, not that the bytes are absent -- they are part of
    // the filename the caller asked for, and echoing them inside one
    // header value is correct. An earlier draft of this assertion
    // looked for the substring anywhere in the head and failed on the
    // very output that proves the defence works, so it checks line
    // starts now.
    for line in head.lines() {
        assert!(
            !line.starts_with("X-Injected"),
            "a CRLF in the name must not become a header: {head}"
        );
    }
    assert_eq!(
        head.lines().count(),
        6,
        "status line plus exactly five headers; a split would add more: {head}"
    );
    // The Content-Disposition *value* itself must carry no raw CR or
    // LF -- asserted on the one line rather than on the whole head,
    // which is CRLF-delimited by construction and so would always
    // contain one.
    let disposition = head
        .lines()
        .find(|l| l.starts_with("Content-Disposition:"))
        .expect("a Content-Disposition header");
    assert!(
        !disposition.contains('\r') && !disposition.contains('\n'),
        "the header value must carry no raw line break: {disposition}"
    );
    assert!(
        disposition.contains("%0D%0A"),
        "the CRLF is encoded into filename*, not silently lost: {disposition}"
    );
    // RFC 5987 percent-encoding of the two non-ASCII characters, as
    // UTF-8 bytes: a-umlaut is C3 A4, and the two CJK characters are
    // E7 99 BA and E8 A1 A8.
    assert!(
        head.contains("filename*=UTF-8''"),
        "the real name must travel in filename*: {head}"
    );
    assert!(
        head.contains("Pr%C3%A4sentation"),
        "the umlaut must survive percent-encoded: {head}"
    );
    assert!(
        head.contains("%E7%99%BA%E8%A1%A8"),
        "the CJK characters must survive percent-encoded: {head}"
    );
    // And the ASCII fallback is still there for clients that ignore
    // filename*, with the non-ASCII characters replaced rather than
    // dropped, so the name keeps its shape.
    assert!(
        head.contains("filename=\"Pr_sentation"),
        "an ASCII fallback must still be offered: {head}"
    );
}

/// **Ctrl+S saves over the file being worked on.** Only that file (the
/// route takes no path), written beside it and swapped in; a file
/// another program changed since is asked about, not replaced; a deck
/// with no file yet is sent to the save sheet, and once that writes it,
/// the new file is where Ctrl+S saves.
#[test]
fn ctrl_s_saves_over_the_file_being_worked_on() {
    let _guard = lock_globals();
    let port = start_test_server();
    let dir = std::env::temp_dir().join(format!("xenon-ctrl-s-{}-{port}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("talk.pptx");
    std::fs::copy(corpus("one-title.pptx"), &file).expect("copy the fixture");
    let slides_in = |path: &std::path::Path| {
        let bytes = std::fs::read(path).expect("read");
        Engine::open(
            &[Blob {
                name: "document",
                bytes: &bytes,
            }],
            "{}",
        )
        .expect("opens")
        .slide_count()
    };
    let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();
    open_deck(&file.to_string_lossy()).expect("open the copy");

    let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(code, 200);
    assert!(state().contains(r#""saved":false"#));
    let (code, body) = http_post(port, "/api/save/here", "");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(slides_in(&file), 2, "the file itself now has the new slide");
    assert!(state().contains(r#""saved":true"#), "{}", state());
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 1, "no temporary file left beside it: {left:?}");

    // Saved again with more work: fine, it is still what we wrote.
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    assert_eq!(slides_in(&file), 3);

    // Another program saves over it: asked about, not replaced...
    std::fs::copy(corpus("one-title.pptx"), &file).expect("someone else's save");
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    let (code, body) = http_post(port, "/api/save/here", "");
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&body).contains(r#""changed":true"#));
    assert_eq!(
        slides_in(&file),
        1,
        "the other program's version is still there"
    );
    // ...unless the person says to.
    assert_eq!(http_post(port, "/api/save/here", "replace").0, 200);
    assert_eq!(slides_in(&file), 4);

    // A new presentation has no file: the page is told to ask where.
    assert_eq!(http_post(port, "/api/new", "").0, 200);
    let (code, body) = http_post(port, "/api/save/here", "");
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&body).contains(r#""choose":true"#));
    // Saved as a copy, that copy becomes its file.
    let fresh = dir.join("fresh.pptx");
    assert_eq!(http_post(port, "/api/save", "").0, 200);
    assert_eq!(
        http_post(port, "/api/save/to", &fresh.to_string_lossy()).0,
        200
    );
    assert!(state().contains("fresh.pptx"), "{}", state());
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    assert_eq!(slides_in(&fresh), 2);
    // Save a copy still never overwrites unasked.
    assert_eq!(http_post(port, "/api/save", "").0, 200);
    assert_eq!(
        http_post(port, "/api/save/to", &file.to_string_lossy()).0,
        409
    );
    let _ = std::fs::remove_dir_all(&dir);

    // The page: the key everywhere, typing included -- it is the first to
    // claim a key, ahead of fields and of everything else -- and the
    // question.
    assert!(UI_HTML.contains("const KEY_CLAIMS = [keySave,"));
    assert!(super::body("function keySave(e) {").contains(
        r#"(e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "s""#
    ));
    assert!(UI_HTML.contains(
        r#"fetch("/api/save/here", { method: "POST", body: replace ? "replace" : "" });"#
    ));
    assert!(UI_HTML.contains(r#"title: "This file was changed somewhere else","#));
    assert!(
        UI_HTML.contains("if (hasFile) return saveHere();"),
        "leaving asks to Save, not only Save a copy"
    );
}

/// **The name at the top renames the presentation.** A deck with a
/// file has the file renamed where it is and is saved there from then
/// on; a name already taken, or one Windows cannot have, is refused and
/// nothing moves; a new deck keeps the name for its first save.
/// Downloads are named after the title.
#[test]
fn the_name_at_the_top_renames_the_presentation() {
    let _guard = lock_globals();
    let data = RecentDir::new("rename");
    let port = start_test_server();
    let dir = std::env::temp_dir().join(format!("xenon-rename-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("talk.pptx");
    std::fs::copy(corpus("one-title.pptx"), &file).expect("copy");
    let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();
    open_deck(&file.to_string_lossy()).expect("open");
    assert!(state().contains(r#""title":"talk""#), "{}", state());

    // Renamed: the file moves, the deck follows it, saves go there.
    let (code, body) = http_post(port, "/api/rename", "  Solar tour.pptx ");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    let renamed = dir.join("Solar tour.pptx");
    assert!(renamed.is_file() && !file.exists());
    assert!(state().contains(r#""title":"Solar tour""#), "{}", state());
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    assert!(!file.exists(), "nothing is written under the old name");
    let recents = String::from_utf8_lossy(&http_call(port, "GET", "/api/recent").1).into_owned();
    assert!(
        recents.contains("Solar tour.pptx") && !recents.contains("talk.pptx"),
        "{recents}"
    );

    // A name already there, or one Windows cannot have: refused, unmoved.
    std::fs::copy(corpus("one-title.pptx"), dir.join("taken.pptx")).expect("copy");
    let (code, body) = http_post(port, "/api/rename", "taken");
    assert_eq!(code, 409, "{}", String::from_utf8_lossy(&body));
    for bad in ["a/b", "what?", "", "   ", "CON", "x:y"] {
        assert_eq!(http_post(port, "/api/rename", bad).0, 400, "{bad:?}");
    }
    assert!(renamed.is_file());
    assert!(state().contains(r#""title":"Solar tour""#), "{}", state());

    // A new deck keeps its name for the first save.
    assert_eq!(http_post(port, "/api/new", "").0, 200);
    assert_eq!(http_post(port, "/api/rename", "Fresh ideas").0, 200);
    assert!(state().contains(r#""title":"Fresh ideas""#), "{}", state());

    drop(data);
    let _ = std::fs::remove_dir_all(&dir);

    // The page: the name is a field; downloads and a first save take it.
    for needle in [
        r#"<input id="deckName" type="text""#,
        r#"res = await fetch("/api/rename", { method: "POST", body: wanted });"#,
        r#"const leaf = deckTitle ? deckTitle + ".pptx""#,
        r#"return base + (deckTitle || "presentation") + ".pptx";"#,
        r#"if (e.key === "Enter") { e.preventDefault(); el.blur(); }"#,
    ] {
        assert!(UI_HTML.contains(needle), "missing: {needle}");
    }
}

/// **A rename takes the old name off the recent list, however the path
/// was spelt when the file was opened.** The list knows a file by its
/// resolved path (`recent::normalise`: one presentation opened by two
/// spellings is one entry), and a path can be resolved only while the
/// file is there. A rename that asked after moving the file looked for
/// the spelling it was given, found no such entry, and left the old name
/// on the home page as a file that no longer exists.
///
/// Here the spelling is a `.` step in the path. On a hosted Windows
/// runner it was the temp folder itself, which Windows hands out there in
/// its short form (`RUNNER~1`): that is how this was found (preview run
/// 48923577007).
#[test]
fn a_rename_takes_the_old_name_off_the_recent_list_however_the_path_was_spelt() {
    let _guard = lock_globals();
    let data = RecentDir::new("rename-spelt");
    let port = start_test_server();
    let dir =
        std::env::temp_dir().join(format!("xenon-rename-spelt-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    std::fs::copy(corpus("one-title.pptx"), dir.join("talk.pptx")).expect("copy");
    let spelt = dir.join(".").join("talk.pptx");
    let recents = || String::from_utf8_lossy(&http_call(port, "GET", "/api/recent").1).into_owned();

    open_deck(&spelt.to_string_lossy()).expect("open");
    assert_eq!(
        recents().matches("talk.pptx").count(),
        2,
        "listed once: {}",
        recents()
    );

    let (code, body) = http_post(port, "/api/rename", "Solar tour");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert!(dir.join("Solar tour.pptx").is_file() && !dir.join("talk.pptx").exists());
    let after = recents();
    assert!(
        after.contains("Solar tour.pptx") && !after.contains("talk.pptx"),
        "{after}"
    );

    drop(data);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Saved automatically, with the old file kept first.** The page
/// saves a moment after every change through the same route as Ctrl+S;
/// the first write over a file in a session copies the file as it was
/// into the backups folder. Save a copy onto an existing file replaces
/// it only when asked (`?replace=1`), keeps the old one, and makes it
/// the deck's own file.
#[test]
fn changes_are_saved_automatically_and_the_old_file_is_kept() {
    let _guard = lock_globals();
    let data = RecentDir::new("autosave");
    let port = start_test_server();
    let dir = std::env::temp_dir().join(format!("xenon-autosave-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("talk.pptx");
    std::fs::copy(corpus("one-title.pptx"), &file).expect("copy");
    let original = std::fs::read(&file).expect("read");
    let backups = || -> Vec<PathBuf> {
        std::fs::read_dir(data.0.join("backups"))
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default()
    };
    let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();
    open_deck(&file.to_string_lossy()).expect("open");

    // Two saves in a session: one backup, of the file as it was.
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    let kept = backups();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        std::fs::read(&kept[0]).unwrap(),
        original,
        "the backup is the file as it was"
    );
    assert!(kept[0].to_string_lossy().ends_with(" talk.pptx"));

    // Save a copy onto another existing file: asked first...
    let other = dir.join("other.pptx");
    std::fs::copy(corpus("one-title.pptx"), &other).expect("copy");
    assert_eq!(http_post(port, "/api/save", "").0, 200);
    let (code, body) = http_post(port, "/api/save/to", &other.to_string_lossy());
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&body).contains(r#""exists":true"#));
    // ...then replaced, kept, and it is the deck's file from now on.
    let (code, body) = http_post(port, "/api/save/to?replace=1", &other.to_string_lossy());
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(backups().len(), 2);
    assert!(
        state().contains("other.pptx") && state().contains(r#""saved":true"#),
        "{}",
        state()
    );
    http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
    assert_eq!(http_post(port, "/api/save/here", "").0, 200);
    let n = |p: &std::path::Path| {
        let b = std::fs::read(p).unwrap();
        Engine::open(
            &[Blob {
                name: "document",
                bytes: &b,
            }],
            "{}",
        )
        .unwrap()
        .slide_count()
    };
    assert_eq!(n(&other), 4);
    assert_eq!(
        n(&file),
        3,
        "the first file keeps what it was last saved with"
    );
    assert_eq!(backups().len(), 2, "one backup per file per session");
    drop(data);
    let _ = std::fs::remove_dir_all(&dir);

    // The page: every applied edit schedules a save; the note says so.
    assert!(UI_HTML.contains("  paintHistory();\n  scheduleAutosave();\n}"));
    assert!(UI_HTML.contains("const AUTOSAVE_AFTER_MS = 2000;"));
    assert!(UI_HTML.contains(r#"<button id="saveState" type="button" hidden></button>"#));
    assert!(UI_HTML.contains(r#"saved: ["Saved", "check", why || "All changes saved"],"#));
    assert!(UI_HTML.contains(
        r#"res = await fetch("/api/save/to?replace=1", { method: "POST", body: target });"#
    ));
    assert!(
        UI_HTML.contains("if ((await saveHereGuarded(false, true)) === \"saved\") return true;"),
        "leaving saves first"
    );
}

/// **Saved work can be left without a question, and only saved work.**
/// `saved` is the document as it is now being in a file: a later edit,
/// or an edit between staging and writing, takes it back.
#[test]
fn saved_means_the_document_as_it_is_now_is_in_a_file() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let says =
        |flag: &str| String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).contains(flag);
    let edit = || http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#).0;
    let stage = || http_post(port, "/api/save", "").0;
    let write = |name: &str| {
        let path = std::env::temp_dir().join(format!(
            "xenon-saved-{}-{port}-{name}.pptx",
            std::process::id()
        ));
        let code = http_post(port, "/api/save/to", &path.to_string_lossy()).0;
        let _ = std::fs::remove_file(&path);
        code
    };

    assert_eq!(edit(), 200);
    assert!(says(r#""saved":false"#));
    assert_eq!(stage(), 200);
    assert!(says(r#""saved":false"#), "staged is not yet written");
    assert_eq!(write("a"), 200);
    assert!(says(r#""saved":true"#));
    assert_eq!(edit(), 200);
    assert!(says(r#""saved":false"#), "edited since");
    assert_eq!(write("b"), 200);
    assert!(
        says(r#""saved":false"#),
        "what was written is the older document"
    );
}
