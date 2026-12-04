//! Version history: which earlier versions of a file are kept, what the
//! list says of them, what one looks like, going back to one and opening
//! one as a copy.

use super::*;
use crate::versions;
use std::path::Path;

/// A scratch data folder, a real server, and a presentation in a folder
/// of its own -- `talk.pptx`, one slide -- for one test.
struct Desk {
    data: RecentDir,
    port: u16,
    dir: PathBuf,
    file: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let data = RecentDir::new(name);
        let port = start_test_server();
        let dir = std::env::temp_dir().join(format!("xenon-{name}-{}-{port}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let file = dir.join("talk.pptx");
        std::fs::copy(corpus("one-title.pptx"), &file).expect("copy");
        Desk {
            data,
            port,
            dir,
            file,
        }
    }

    /// The copies in the versions folder, by name.
    fn kept(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(self.data.0.join("backups"))
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        out.sort();
        out
    }

    /// `/api/versions` as text.
    fn listing(&self) -> String {
        let (code, body) = http_call(self.port, "GET", "/api/versions");
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
        String::from_utf8_lossy(&body).into_owned()
    }

    /// The versions the list names, newest first: `(v, when)`.
    fn listed(&self) -> Vec<(u64, u64)> {
        let number = |s: &str| -> u64 {
            s.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .expect("a number")
        };
        self.listing()
            .split(r#"{"v":"#)
            .skip(1)
            .map(|row| {
                let when = row.split(r#""when":"#).nth(1).expect("a when");
                (number(row), number(when))
            })
            .collect()
    }

    /// The copy the list calls `v`.
    fn copy_of(&self, v: u64) -> PathBuf {
        self.kept()
            .into_iter()
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(&format!("{v} ")))
            })
            .expect("that version's copy")
    }

    fn add_slide(&self) {
        let (code, body) = http_post(self.port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    }

    fn save(&self) {
        let (code, body) = http_post(self.port, "/api/save/here", "");
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    }

    fn state(&self) -> String {
        String::from_utf8_lossy(&http_call(self.port, "GET", "/api/deck").1).into_owned()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// How many slides the presentation at `path` has, by the engine.
fn slides_in(path: &Path) -> u32 {
    let bytes = std::fs::read(path).expect("read");
    Engine::open(
        &[Blob {
            name: "document",
            bytes: &bytes,
        }],
        "{}",
    )
    .expect("a presentation")
    .slide_count()
}

/// Ten minutes pass: the session's next save is due to keep a version.
fn ten_minutes_pass() {
    let mut guard = SESSION.lock().expect("session");
    let session = guard.as_mut().expect("a deck");
    session.versions_at = session
        .versions_at
        .saturating_sub(versions::KEEP_EVERY_SECS);
}

/// **A version when the file is first written over, then one every ten
/// minutes.** The first is the file as it was opened. Later ones are the
/// file as it stood when ten minutes had passed, so a long sitting leaves
/// a way back to more than its beginning. The same contents are never
/// kept twice.
#[test]
fn a_version_is_kept_first_and_then_every_ten_minutes() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-kept");
    let original = std::fs::read(&desk.file).expect("read");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    assert!(desk.listing().contains(r#""has_file":true"#));
    assert!(desk
        .listing()
        .contains(r#""every_min":10,"keeps":30,"versions":[]"#));

    // The first save keeps the file as it was; the next, moments later,
    // keeps nothing.
    desk.add_slide();
    desk.save();
    desk.add_slide();
    desk.save();
    let first = desk.listed();
    assert_eq!(first.len(), 1, "{}", desk.listing());
    let copy = desk.copy_of(first[0].0);
    assert_eq!(std::fs::read(&copy).expect("read"), original);
    let name = copy
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    let key = recent::key_of(&recent::normalise(&desk.file.to_string_lossy()));
    assert_eq!(name, format!("{} {key} talk.pptx", first[0].0));

    // Ten minutes on, the save keeps the file as it stands: three slides.
    ten_minutes_pass();
    desk.add_slide();
    desk.save();
    let second = desk.listed();
    assert_eq!(second.len(), 2, "{}", desk.listing());
    assert_eq!(second[1], first[0], "the older one is still there, last");
    assert_eq!(slides_in(&desk.copy_of(second[0].0)), 3);
    assert!(second[0].1 >= second[1].1, "newest first: {second:?}");

    // Another ten minutes and a save: the four slides written last time.
    // Ten more and a save with nothing changed: those are kept already.
    ten_minutes_pass();
    desk.save();
    assert_eq!(desk.listed().len(), 3);
    assert_eq!(slides_in(&desk.copy_of(desk.listed()[0].0)), 4);
    ten_minutes_pass();
    desk.save();
    assert_eq!(
        desk.listed().len(),
        3,
        "the same contents are not kept twice"
    );
    let numbers: Vec<u64> = desk.listed().iter().map(|v| v.0).collect();
    let mut distinct = numbers.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        numbers.len(),
        "one number each: {numbers:?}"
    );
}

/// **What another program wrote is kept when it is replaced.** A file
/// changed elsewhere is not written over unasked; when the person says
/// to replace it, what was there becomes a version, however recently the
/// session last kept one.
#[test]
fn another_programs_work_is_kept_when_it_is_replaced() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-theirs");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    assert_eq!(desk.listed().len(), 1);

    std::fs::copy(corpus("three-slides.pptx"), &desk.file).expect("copy");
    let theirs = std::fs::read(&desk.file).expect("read");
    desk.add_slide();
    desk.add_slide();
    let (code, body) = http_post(desk.port, "/api/save/here", "");
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&body).contains(r#""changed":true"#));
    assert_eq!(std::fs::read(&desk.file).expect("read"), theirs);
    assert_eq!(desk.listed().len(), 1, "nothing is kept by a refusal");

    let (code, body) = http_post(desk.port, "/api/save/here", "replace");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(
        slides_in(&desk.file),
        4,
        "this session's work is in the file"
    );
    let listed = desk.listed();
    assert_eq!(listed.len(), 2, "{}", desk.listing());
    assert_eq!(
        std::fs::read(desk.copy_of(listed[0].0)).expect("read"),
        theirs,
        "and theirs is a version"
    );
}

/// **A file is not written over without its copy.** When the version
/// cannot be kept the first save of a session is refused and the file is
/// as it was.
#[test]
fn a_file_is_not_written_over_when_its_version_cannot_be_kept() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-blocked");
    let original = std::fs::read(&desk.file).expect("read");
    // Where the versions folder should be, a file: nothing can be kept.
    std::fs::write(desk.data.0.join("backups"), b"in the way").expect("write");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    let (code, body) = http_post(desk.port, "/api/save/here", "");
    assert_eq!(code, 400, "{}", String::from_utf8_lossy(&body));
    assert_eq!(std::fs::read(&desk.file).expect("read"), original);
    assert!(
        desk.state().contains(r#""saved":false"#),
        "{}",
        desk.state()
    );
}

/// **A version looks the way the engine draws it** (VV-INV-1). The list's
/// small picture and the larger one are the engine's own PNG of that
/// version's bytes, byte for byte; the slide count and size are the
/// engine's as well.
#[test]
fn a_version_shows_as_the_engine_draws_it() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-shown");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    ten_minutes_pass();
    desk.add_slide();
    desk.save();
    let listed = desk.listed();
    assert_eq!(listed.len(), 2);
    let (newer, older) = (listed[0].0, listed[1].0);

    let bytes = std::fs::read(desk.copy_of(newer)).expect("read");
    let mut engine = Engine::open(
        &[Blob {
            name: "document",
            bytes: &bytes,
        }],
        "{}",
    )
    .expect("open");
    let (cx, cy) = engine.slide_size_emu();
    let (code, info) = http_call(desk.port, "GET", &format!("/api/version?v={newer}"));
    assert_eq!(code, 200);
    let info = String::from_utf8_lossy(&info).into_owned();
    assert!(
        info.contains(&format!(
            r#""slide_count":2,"slide_cx_emu":{cx},"slide_cy_emu":{cy}"#
        )),
        "{info}"
    );

    for (n, scale) in [(0, "0.25"), (0, "1"), (1, "0.5")] {
        let own = engine
            .render_png(n, &format!(r#"{{"scale":{scale}}}"#))
            .expect("the engine's own picture");
        let target = format!("/api/version/slide?v={newer}&n={n}&scale={scale}");
        for _ in 0..2 {
            let (code, png) = http_call(desk.port, "GET", &target);
            assert_eq!(code, 200, "{target}");
            assert!(
                png == own,
                "{target} is the engine's picture, byte for byte"
            );
        }
    }
    // The older version is a different presentation: one slide.
    let (code, info) = http_call(desk.port, "GET", &format!("/api/version?v={older}"));
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&info).contains(r#""slide_count":1,"#));
    // A slide it does not have is the engine's own refusal, not a picture.
    let (code, body) = http_call(
        desk.port,
        "GET",
        &format!("/api/version/slide?v={older}&n=7&scale=1"),
    );
    assert_eq!(code, 400);
    assert!(body.starts_with(b"{"), "{}", String::from_utf8_lossy(&body));

    // A version is asked for by a number from the list and nothing else.
    for bad in ["", "abc", "12x", "..%2Ftalk.pptx", "1234567890123"] {
        let (code, _) = http_call(desk.port, "GET", &format!("/api/version?v={bad}"));
        assert_eq!(code, 400, "{bad:?}");
    }
    let (code, body) = http_call(desk.port, "GET", "/api/version/slide?v=7&n=0&scale=0.25");
    assert_eq!(code, 404);
    assert!(String::from_utf8_lossy(&body).contains(r#""gone":true"#));
    assert_eq!(http_post(desk.port, "/api/version/done", "").0, 200);
}

/// **Going back puts the version in the file and keeps what was there.**
/// Edits not yet saved are written and kept first, so the step back can
/// itself be taken back; the file then holds the version's bytes exactly,
/// and the deck that is open is that version, with nothing to undo.
#[test]
fn going_back_puts_the_version_in_the_file_and_keeps_what_was_there() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-restore");
    let original = std::fs::read(&desk.file).expect("read");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    desk.add_slide(); // three slides, not saved
    let first = desk.listed()[0].0;

    let (code, body) = http_post(desk.port, "/api/version/restore", &first.to_string());
    let state = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{state}");
    assert!(state.contains(r#""slide_count":1,"#), "{state}");
    assert!(state.contains(r#""edited":false"#), "{state}");
    assert!(state.contains(r#""can_undo":false"#), "{state}");
    assert_eq!(json_field(&state, "title"), Some("talk"));
    assert_eq!(std::fs::read(&desk.file).expect("read"), original);

    // What was open -- three slides, never saved -- is in the list now.
    let listed = desk.listed();
    assert_eq!(listed.len(), 2, "{}", desk.listing());
    assert_eq!(listed[1].0, first);
    assert_eq!(slides_in(&desk.copy_of(listed[0].0)), 3);

    // And can be gone back to. Nothing new is kept by that: the file
    // held the first version, which is in the list already.
    let (code, body) = http_post(desk.port, "/api/version/restore", &listed[0].0.to_string());
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(slides_in(&desk.file), 3);
    assert!(desk.state().contains(r#""slide_count":3,"#));
    assert_eq!(desk.listed(), listed);

    // The session goes on from there as from any opened file.
    desk.add_slide();
    desk.save();
    assert_eq!(slides_in(&desk.file), 4);
    assert_eq!(desk.listed(), listed, "a version was kept moments ago");
}

/// **Going back refuses what it cannot do safely**, and changes nothing
/// when it refuses: no file yet, a number that is not in the list, a copy
/// the engine will not open, and a file another program has changed.
#[test]
fn going_back_refuses_what_it_cannot_do_safely() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-refused");

    close_session().expect("close");
    assert_eq!(http_call(desk.port, "GET", "/api/versions").0, 400);
    assert_eq!(http_post(desk.port, "/api/version/restore", "1").0, 400);

    // A presentation with no file has no versions and nothing to go back to.
    open_blank_deck().expect("new");
    assert!(desk.listing().contains(r#""has_file":false"#));
    assert!(desk.listed().is_empty());
    let (code, body) = http_post(desk.port, "/api/version/restore", "1");
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&body).contains(r#""choose":true"#));

    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    let first = desk.listed()[0].0;
    let saved = std::fs::read(&desk.file).expect("read");
    for (body, status) in [("", 400), ("first", 400), ("7", 404)] {
        assert_eq!(
            http_post(desk.port, "/api/version/restore", body).0,
            status,
            "{body:?}"
        );
    }

    // A copy the engine will not open is refused before anything moves.
    let copy = desk.copy_of(first);
    let good = std::fs::read(&copy).expect("read");
    std::fs::write(&copy, b"not a presentation").expect("write");
    let (code, body) = http_post(desk.port, "/api/version/restore", &first.to_string());
    assert_eq!(code, 400);
    assert!(String::from_utf8_lossy(&body).contains("cannot be opened"));
    assert_eq!(std::fs::read(&desk.file).expect("read"), saved);
    assert!(desk.state().contains(r#""slide_count":2,"#));
    std::fs::write(&copy, &good).expect("write");

    // Another program writes to the file: its work is not replaced.
    std::fs::copy(corpus("three-slides.pptx"), &desk.file).expect("copy");
    let theirs = std::fs::read(&desk.file).expect("read");
    let (code, body) = http_post(desk.port, "/api/version/restore", &first.to_string());
    assert_eq!(code, 409, "{}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains(r#""changed":true"#));
    assert_eq!(std::fs::read(&desk.file).expect("read"), theirs);
    assert!(desk.state().contains(r#""slide_count":2,"#));
    assert_eq!(desk.listed().len(), 1);
}

/// **A version opens as a copy beside the file**, under a name that is
/// never one already taken, and the presentation's own file is left as
/// its last save. Edits not yet saved are saved to it first. The copy
/// starts a history of its own.
#[test]
fn a_version_opens_as_a_copy_beside_the_file() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-copy");
    let original = std::fs::read(&desk.file).expect("read");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    desk.add_slide(); // three slides, not saved
    let first = desk.listed()[0].0;
    let copy_route = format!("/api/version/copy?v={first}");

    // A name that cannot be a file's is refused, and nothing is written.
    for bad in ["", "   ", "a/b", "CON"] {
        let (code, _) = http_post(desk.port, &copy_route, bad);
        assert_eq!(code, 400, "{bad:?}");
    }
    assert_eq!(std::fs::read_dir(&desk.dir).expect("dir").count(), 1);
    assert!(desk.state().contains("talk.pptx"));

    let (code, body) = http_post(desk.port, &copy_route, "talk (earlier)");
    let state = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{state}");
    let copy = desk.dir.join("talk (earlier).pptx");
    assert_eq!(std::fs::read(&copy).expect("read"), original);
    assert_eq!(json_field(&state, "title"), Some("talk (earlier)"));
    assert!(state.contains(r#""slide_count":1,"#), "{state}");
    assert_eq!(slides_in(&desk.file), 3, "what was open was saved first");

    // The copy is a file of its own: no versions yet, and its first save
    // keeps it as it was made.
    assert!(desk.listed().is_empty(), "{}", desk.listing());
    desk.add_slide();
    desk.save();
    let own = desk.listed();
    assert_eq!(own.len(), 1);
    assert_eq!(
        std::fs::read(desk.copy_of(own[0].0)).expect("read"),
        original
    );
    assert_eq!(slides_in(&desk.file), 3, "the first file is not touched");

    // The same name again, from the first file: the next free one.
    open_deck(&desk.file.to_string_lossy()).expect("open");
    let before = std::fs::read(&copy).expect("read");
    let (code, body) = http_post(desk.port, &copy_route, "talk (earlier).pptx");
    let state = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(code, 200, "{state}");
    assert_eq!(json_field(&state, "title"), Some("talk (earlier) (2)"));
    assert_eq!(
        std::fs::read(desk.dir.join("talk (earlier) (2).pptx")).expect("read"),
        original
    );
    assert_eq!(
        std::fs::read(&copy).expect("read"),
        before,
        "never replaced"
    );
}

/// **Versions belong to one file.** They follow it when it is renamed
/// here, a file of the same name in another folder does not see them, and
/// copies kept before versions were filed by path are still listed for a
/// file of their name.
#[test]
fn versions_follow_a_rename_and_are_told_apart_by_folder() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-owner");
    open_deck(&desk.file.to_string_lossy()).expect("open");
    desk.add_slide();
    desk.save();
    let listed = desk.listed();
    assert_eq!(listed.len(), 1);

    // Another talk.pptx, in another folder: not its history.
    let elsewhere = desk.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("folder");
    let twin = elsewhere.join("talk.pptx");
    std::fs::copy(corpus("three-slides.pptx"), &twin).expect("copy");
    open_deck(&twin.to_string_lossy()).expect("open");
    assert!(desk.listed().is_empty(), "{}", desk.listing());
    // An older copy, named for the file alone, is listed for it.
    let backups = desk.data.0.join("backups");
    std::fs::copy(corpus("minimal.pptx"), backups.join("1700000000 talk.pptx")).expect("copy");
    let old = desk.listed();
    assert_eq!(old.len(), 1, "{}", desk.listing());
    assert_eq!(old[0].0, 1_700_000_000);
    assert!(old[0].1 <= 1_700_000_000, "never later than its name says");

    // Renamed from the name at the top: the versions go with the file.
    open_deck(&desk.file.to_string_lossy()).expect("open");
    assert_eq!(desk.listed().len(), 2, "its own and the older copy");
    let (code, body) = http_post(desk.port, "/api/rename", "solar tour");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    let renamed = desk.dir.join("solar tour.pptx");
    assert!(renamed.is_file());
    assert_eq!(desk.listed().len(), 2, "{}", desk.listing());
    let key = recent::key_of(&recent::normalise(&renamed.to_string_lossy()));
    for copy in desk.kept() {
        let name = copy
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        assert!(name.ends_with(&format!(" {key} solar tour.pptx")), "{name}");
    }
    // The twin's history went with the older copy: it has none now.
    open_deck(&twin.to_string_lossy()).expect("open");
    assert!(desk.listed().is_empty());
}

/// **The folder cannot grow without bound.** Thirty versions of a file
/// are kept, the oldest and the newest among them always; two hundred of
/// all files together, the oldest of other files going first.
#[test]
fn old_versions_are_let_go_but_never_the_oldest_or_the_newest() {
    let _guard = lock_globals();
    let desk = Desk::new("versions-thinned");
    let of = |path: &Path| -> Vec<Vec<u8>> {
        versions::list_for(path)
            .iter()
            .map(|v| std::fs::read(&v.path).expect("read"))
            .collect()
    };
    for round in 0..40_u32 {
        std::fs::write(&desk.file, format!("contents {round}")).expect("write");
        versions::keep(&desk.file).expect("kept");
    }
    let kept = of(&desk.file);
    assert_eq!(kept.len(), versions::MAX_PER_FILE);
    assert_eq!(kept[0], b"contents 39", "the newest");
    assert_eq!(kept[kept.len() - 1], b"contents 0", "the oldest");

    // Seven more files, thirty versions each: over two hundred in all.
    for file in 0..7_u32 {
        let other = desk.dir.join(format!("other {file}.pptx"));
        for round in 0..30_u32 {
            std::fs::write(&other, format!("other {file} {round}")).expect("write");
            versions::keep(&other).expect("kept");
        }
    }
    assert!(desk.kept().len() <= 200, "{}", desk.kept().len());
    let last = desk.dir.join("other 6.pptx");
    assert_eq!(
        of(&last).len(),
        versions::MAX_PER_FILE,
        "the file in hand keeps all of its own"
    );
    assert!(
        of(&desk.file).len() < versions::MAX_PER_FILE,
        "the oldest file gave way"
    );
}
