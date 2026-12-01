//! Recently opened presentations -- the start page's "Recent" list.
//!
//! **This is the one piece of state the viewer keeps between runs**, and it
//! is deliberately small and plain: a tab-separated list of the last
//! [`MAX_ENTRIES`] files a person opened or saved, and for each a small
//! picture of its first slide. Both live in the user's own per-application
//! data folder ([`data_dir`]), never beside the presentations, and nothing
//! here is sent anywhere: VV-INV-2's "deck bytes never leave the process"
//! is untouched, because the list holds paths, not presentations.
//!
//! **Still engine pixels only (VV-INV-1).** A stored picture is the exact
//! byte output of one earlier `Engine::render_png` call, written to disk
//! and served back unmodified. This module cannot draw; it can only keep.
//!
//! **Why tab-separated text and not JSON.** This crate has zero third-party
//! dependencies and no JSON *parser* (it only ever writes JSON). A line per
//! entry with three tab-separated fields needs no parser worth the name,
//! survives a half-written file (unreadable lines are skipped), and can be
//! read by a person. A path containing a tab or a line break -- legal on
//! some filesystems, never seen in practice -- is simply not remembered.
//!
//! **Tests never touch a real person's list.** Under `cfg(test)`,
//! [`data_dir`] answers only with a directory a test installed through
//! [`set_dir`], and with nothing otherwise -- so the hundreds of
//! `open_deck` calls in this crate's own test suite record nowhere.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::http;

/// How many presentations are remembered. Enough to fill the start page's
/// grid twice over; few enough that the list stays a list.
pub const MAX_ENTRIES: usize = 12;

const LIST_FILE: &str = "recent.tsv";
const THUMB_DIR: &str = "thumbs";
/// First line of the list file. A file that does not start with it is
/// treated as empty rather than guessed at.
const HEADER: &str = "xenon-recent 1";

/// One remembered presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Absolute path, as normalised by [`normalise`].
    pub path: String,
    /// When it was last opened or saved here, seconds since the Unix epoch.
    pub opened_unix: u64,
    /// Its slide count at that moment.
    pub slides: u32,
}

/// Serialises every read-modify-write of the list: the accept loop is
/// thread-per-connection, and two opens landing together must not each
/// write a list missing the other.
static LOCK: Mutex<()> = Mutex::new(());

/// A folder named explicitly for this process: `--data-dir` on the command
/// line, or a test's scratch folder. Wins over everything in [`data_dir`].
static EXPLICIT_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Point [`data_dir`] at `dir` for the rest of this process, or back at
/// its default with `None`.
pub fn set_dir(dir: Option<PathBuf>) {
    if let Ok(mut slot) = EXPLICIT_DIR.lock() {
        *slot = dir;
    }
}

/// Where the list lives, or `None` when this machine offers no such place
/// (in which case the viewer simply remembers nothing).
///
/// A folder given with `--data-dir` ([`set_dir`]) wins, then the
/// `XENON_DATA_DIR` environment variable, for a person who wants the list
/// elsewhere. Otherwise the platform's own per-user application-data
/// folder: `%LOCALAPPDATA%\Xenon` on Windows, `~/Library/Application
/// Support/Xenon` on macOS, and `$XDG_DATA_HOME/xenon` (or
/// `~/.local/share/xenon`) elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(explicit) = EXPLICIT_DIR.lock().ok().and_then(|slot| slot.clone()) {
        return Some(explicit);
    }
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        resolve_data_dir(
            &|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()),
            cfg!(windows),
            cfg!(target_os = "macos"),
        )
    }
}

/// [`data_dir`]'s decision, with the environment passed in so it can be
/// tested without touching the real one.
#[cfg_attr(test, allow(dead_code))]
fn resolve_data_dir(
    env: &dyn Fn(&str) -> Option<String>,
    windows: bool,
    macos: bool,
) -> Option<PathBuf> {
    if let Some(explicit) = env("XENON_DATA_DIR") {
        return Some(PathBuf::from(explicit));
    }
    if windows {
        return env("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Xenon"));
    }
    let home = env("HOME").map(PathBuf::from);
    if macos {
        return home.map(|h| h.join("Library").join("Application Support").join("Xenon"));
    }
    env("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".local").join("share")))
        .map(|base| base.join("xenon"))
}

/// The one sanctioned `SystemTime::now()` call site in this crate.
///
/// `clippy.toml` bans it workspace-wide for ARCH-REQ-11, whose concern is
/// ambient time reaching a *deterministic output* -- render or serialize
/// bytes. "When did this person last open this file" is host UI state that
/// never reaches the engine or anything it writes, which makes this the
/// same kind of documented exception `xenon_core::obs::wall_clock_now` is,
/// kept to one function for the same reason: the whole exception is one
/// grep away.
#[allow(clippy::disallowed_methods)]
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `path` as the list stores it: absolute and canonical where the file can
/// be resolved, so one presentation opened by two spellings is one entry.
/// A path that cannot be resolved (already deleted, say) is kept as given.
pub fn normalise(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(canonical) => crate::files::strip_verbatim_prefix(&canonical.to_string_lossy()),
        Err(_) => path.to_string(),
    }
}

/// Whether two stored paths name the same file. Windows paths compare
/// without regard to case, as the filesystem does.
fn same_file(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// A short, stable name for one entry: 64-bit FNV-1a of its path, in hex.
///
/// It names the entry's picture on disk and is what the page sends back to
/// say "this one" -- so no file path ever appears in a URL, and the picture
/// endpoint can only ever be asked for a 16-digit hex name inside this
/// module's own folder, never for a path.
pub fn key_of(path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.bytes() {
        let byte = if cfg!(windows) {
            byte.to_ascii_lowercase()
        } else {
            byte
        };
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Whether `raw` has the shape [`key_of`] produces. The picture and remove
/// endpoints refuse anything else before it gets near a filename.
pub fn is_key(raw: &str) -> bool {
    raw.len() == 16 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse(text: &str) -> Vec<Entry> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Vec::new();
    }
    let mut out: Vec<Entry> = Vec::new();
    for line in lines {
        let mut fields = line.splitn(3, '\t');
        let (Some(when), Some(count), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(opened_unix), Ok(slides)) = (when.parse::<u64>(), count.parse::<u32>()) else {
            continue;
        };
        if path.is_empty() || out.iter().any(|e| same_file(&e.path, path)) {
            continue;
        }
        out.push(Entry {
            path: path.to_string(),
            opened_unix,
            slides,
        });
        if out.len() == MAX_ENTRIES {
            break;
        }
    }
    out
}

fn render(entries: &[Entry]) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    for entry in entries {
        out.push_str(&format!(
            "{}\t{}\t{}\n",
            entry.opened_unix, entry.slides, entry.path
        ));
    }
    out
}

/// The remembered presentations, most recent first. A missing or
/// unreadable list is an empty one.
pub fn load(dir: &Path) -> Vec<Entry> {
    std::fs::read_to_string(dir.join(LIST_FILE))
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Write the list by replacing it whole: a temporary file, then a rename,
/// so a crash mid-write leaves the old list rather than half of a new one.
fn save(dir: &Path, entries: &[Entry]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let staged = dir.join(format!("{LIST_FILE}.tmp"));
    std::fs::write(&staged, render(entries))?;
    std::fs::rename(&staged, dir.join(LIST_FILE))
}

fn thumb_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(THUMB_DIR).join(format!("{key}.png"))
}

/// Remember that `path` was just opened (or saved) with `slides` slides,
/// moving it to the front. Returns the entry's [`key_of`], or `None` when
/// nothing was recorded.
///
/// Failing to write is not an error worth interrupting an open for: the
/// presentation is open either way, and the list is a convenience.
pub fn record(dir: &Path, path: &str, slides: u32, now_unix: u64) -> Option<String> {
    if path.is_empty() || path.contains(['\t', '\n', '\r']) {
        return None;
    }
    let _guard = LOCK.lock().ok()?;
    let mut entries = load(dir);
    entries.retain(|e| !same_file(&e.path, path));
    entries.insert(
        0,
        Entry {
            path: path.to_string(),
            opened_unix: now_unix,
            slides,
        },
    );
    // Whatever falls off the end takes its picture with it.
    while entries.len() > MAX_ENTRIES {
        if let Some(gone) = entries.pop() {
            let _ = std::fs::remove_file(thumb_path(dir, &key_of(&gone.path)));
        }
    }
    save(dir, &entries).ok()?;
    Some(key_of(path))
}

/// Forget one entry, and its picture. `true` when something was removed.
pub fn remove(dir: &Path, key: &str) -> bool {
    let Ok(_guard) = LOCK.lock() else {
        return false;
    };
    let mut entries = load(dir);
    let before = entries.len();
    entries.retain(|e| key_of(&e.path) != key);
    if entries.len() == before {
        return false;
    }
    let _ = std::fs::remove_file(thumb_path(dir, key));
    save(dir, &entries).is_ok()
}

/// Forget everything: the list and every picture. The presentations
/// themselves are not touched -- this module never had them.
pub fn clear(dir: &Path) -> bool {
    let Ok(_guard) = LOCK.lock() else {
        return false;
    };
    for entry in load(dir) {
        let _ = std::fs::remove_file(thumb_path(dir, &key_of(&entry.path)));
    }
    save(dir, &[]).is_ok()
}

/// Keep `png` -- engine bytes, verbatim -- as the picture for `key`.
pub fn store_thumb(dir: &Path, key: &str, png: &[u8]) {
    if !is_key(key) {
        return;
    }
    let folder = dir.join(THUMB_DIR);
    if std::fs::create_dir_all(&folder).is_ok() {
        let _ = std::fs::write(thumb_path(dir, key), png);
    }
}

/// The picture stored for `key`, exactly as it was stored.
pub fn thumb(dir: &Path, key: &str) -> Option<Vec<u8>> {
    if !is_key(key) {
        return None;
    }
    std::fs::read(thumb_path(dir, key)).ok()
}

/// The start page's view of the list:
/// `{"recent_version":"0.1","enabled":bool,"entries":[{"key","path","name",
/// "folder","opened_unix","slides","exists","thumb"}]}`.
///
/// `exists` is checked now, not remembered: a presentation that has since
/// been moved or deleted is shown as missing rather than offered as if it
/// would open. `enabled` is `false` when this machine has no place to keep
/// a list, so the page can say so instead of showing a list that never
/// fills.
pub fn list_json(dir: Option<&Path>) -> String {
    let Some(dir) = dir else {
        return r#"{"recent_version":"0.1","enabled":false,"entries":[]}"#.to_string();
    };
    let mut out = String::from(r#"{"recent_version":"0.1","enabled":true,"entries":["#);
    for (i, entry) in load(dir).iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let path = Path::new(&entry.path);
        let name = path
            .file_name()
            .map_or_else(|| entry.path.clone(), |n| n.to_string_lossy().to_string());
        let folder = path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let key = key_of(&entry.path);
        out.push_str(&format!(
            r#"{{"key":"{key}","path":"{}","name":"{}","folder":"{}","opened_unix":{},"slides":{},"exists":{},"thumb":{}}}"#,
            http::json_escape(&entry.path),
            http::json_escape(&name),
            http::json_escape(&folder),
            entry.opened_unix,
            entry.slides,
            path.is_file(),
            thumb_path(dir, &key).is_file(),
        ));
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A fresh, empty directory under the build's own temp area.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("xenon-recent-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    #[test]
    fn the_newest_goes_first_and_reopening_moves_rather_than_duplicates() {
        let dir = scratch("order");
        record(&dir, "/decks/a.pptx", 3, 100).expect("a");
        record(&dir, "/decks/b.pptx", 5, 200).expect("b");
        record(&dir, "/decks/a.pptx", 4, 300).expect("a again");
        let list = load(&dir);
        assert_eq!(
            list,
            vec![
                Entry {
                    path: "/decks/a.pptx".into(),
                    opened_unix: 300,
                    slides: 4
                },
                Entry {
                    path: "/decks/b.pptx".into(),
                    opened_unix: 200,
                    slides: 5
                },
            ]
        );
    }

    #[test]
    fn the_list_is_capped_and_an_evicted_entry_loses_its_picture() {
        let dir = scratch("cap");
        let first = record(&dir, "/decks/0.pptx", 1, 1).expect("first");
        store_thumb(&dir, &first, b"png-bytes");
        assert_eq!(thumb(&dir, &first).as_deref(), Some(&b"png-bytes"[..]));
        for i in 1..=MAX_ENTRIES {
            record(&dir, &format!("/decks/{i}.pptx"), 1, 1 + i as u64).expect("record");
        }
        let list = load(&dir);
        assert_eq!(list.len(), MAX_ENTRIES);
        assert!(
            list.iter().all(|e| e.path != "/decks/0.pptx"),
            "the oldest fell off"
        );
        assert_eq!(thumb(&dir, &first), None, "and its picture went with it");
    }

    #[test]
    fn removing_and_clearing_forget_entries_and_their_pictures() {
        let dir = scratch("remove");
        let a = record(&dir, "/decks/a.pptx", 1, 1).expect("a");
        let b = record(&dir, "/decks/b.pptx", 1, 2).expect("b");
        store_thumb(&dir, &a, b"a");
        store_thumb(&dir, &b, b"b");

        assert!(remove(&dir, &a));
        assert!(!remove(&dir, &a), "already gone");
        assert_eq!(load(&dir).len(), 1);
        assert_eq!(thumb(&dir, &a), None);
        assert_eq!(thumb(&dir, &b).as_deref(), Some(&b"b"[..]));

        assert!(clear(&dir));
        assert!(load(&dir).is_empty());
        assert_eq!(thumb(&dir, &b), None);
    }

    /// A damaged list degrades to what can still be read, never to a crash
    /// and never to invented entries.
    #[test]
    fn a_damaged_list_reads_as_what_survives() {
        assert!(parse("").is_empty());
        assert!(parse("not the header\n1\t2\t/x.pptx\n").is_empty());
        let text = format!(
            "{HEADER}\n10\t2\t/ok.pptx\nnot-a-number\t2\t/bad.pptx\n11\t\n\n12\t3\t/ok.pptx\n13\t4\t/also ok.pptx\n"
        );
        assert_eq!(
            parse(&text),
            vec![
                Entry {
                    path: "/ok.pptx".into(),
                    opened_unix: 10,
                    slides: 2
                },
                Entry {
                    path: "/also ok.pptx".into(),
                    opened_unix: 13,
                    slides: 4
                },
            ]
        );
    }

    /// A path the line format cannot carry is not remembered, rather than
    /// being written in a way that would corrupt its neighbours.
    #[test]
    fn a_path_with_a_tab_or_newline_is_not_recorded() {
        let dir = scratch("tab");
        assert_eq!(record(&dir, "/decks/a\tb.pptx", 1, 1), None);
        assert_eq!(record(&dir, "/decks/a\nb.pptx", 1, 1), None);
        assert!(load(&dir).is_empty());
    }

    /// Keys are 16 hex digits and nothing else gets near a filename.
    #[test]
    fn keys_are_hex_and_the_picture_store_refuses_anything_else() {
        let key = key_of("/decks/a.pptx");
        assert!(is_key(&key), "{key}");
        assert_ne!(key, key_of("/decks/b.pptx"));
        for bad in [
            "",
            "abc",
            "../../etc/passwd",
            "0123456789abcdeg",
            "0123456789abcdef0",
        ] {
            assert!(!is_key(bad), "{bad:?}");
        }
        let dir = scratch("keys");
        store_thumb(&dir, "../escape", b"x");
        assert_eq!(thumb(&dir, "../escape"), None);
        assert!(!dir.join("escape.png").exists());
        assert!(!dir.parent().unwrap().join("escape.png").exists());
    }

    #[test]
    fn the_listing_reports_missing_files_and_stored_pictures() {
        let dir = scratch("json");
        let real = dir.join("real deck.pptx");
        std::fs::write(&real, b"x").expect("a file to find");
        let real = real.to_string_lossy().to_string();
        let key = record(&dir, &real, 7, 42).expect("real");
        store_thumb(&dir, &key, b"png");
        record(&dir, "/no/such/gone.pptx", 2, 43).expect("gone");

        let json = list_json(Some(&dir));
        assert!(
            json.starts_with(r#"{"recent_version":"0.1","enabled":true,"entries":[{"#),
            "{json}"
        );
        assert!(json.contains(r#""name":"gone.pptx""#), "{json}");
        assert!(
            json.contains(r#""opened_unix":43,"slides":2,"exists":false,"thumb":false"#),
            "{json}"
        );
        assert!(json.contains(r#""name":"real deck.pptx""#), "{json}");
        assert!(
            json.contains(r#""opened_unix":42,"slides":7,"exists":true,"thumb":true"#),
            "{json}"
        );
        assert!(json.contains(&format!(r#""key":"{key}""#)), "{json}");

        assert_eq!(
            list_json(None),
            r#"{"recent_version":"0.1","enabled":false,"entries":[]}"#
        );
    }

    #[test]
    fn the_data_folder_follows_each_platforms_own_convention() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| (*v).to_string())
            }
        };
        assert_eq!(
            resolve_data_dir(
                &env(&[("LOCALAPPDATA", r"C:\Users\me\AppData\Local")]),
                true,
                false
            ),
            Some(PathBuf::from(r"C:\Users\me\AppData\Local").join("Xenon"))
        );
        assert_eq!(
            resolve_data_dir(&env(&[("HOME", "/Users/me")]), false, true),
            Some(PathBuf::from("/Users/me/Library/Application Support/Xenon"))
        );
        assert_eq!(
            resolve_data_dir(&env(&[("HOME", "/home/me")]), false, false),
            Some(PathBuf::from("/home/me/.local/share/xenon"))
        );
        assert_eq!(
            resolve_data_dir(
                &env(&[("HOME", "/home/me"), ("XDG_DATA_HOME", "/data")]),
                false,
                false
            ),
            Some(PathBuf::from("/data/xenon"))
        );
        // An explicit override wins everywhere; nothing to go on is nothing.
        assert_eq!(
            resolve_data_dir(
                &env(&[("XENON_DATA_DIR", "/elsewhere"), ("HOME", "/home/me")]),
                false,
                false
            ),
            Some(PathBuf::from("/elsewhere"))
        );
        assert_eq!(resolve_data_dir(&env(&[]), true, false), None);
        assert_eq!(resolve_data_dir(&env(&[]), false, false), None);
    }
}
