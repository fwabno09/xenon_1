//! Finding a presentation to open: browsing this machine's folders ("open
//! any deck on this machine" without a path box), and the pictures beside
//! the recent list.
//!
//! Lists *names*; opens nothing and reads no file contents. Its reach is
//! the reach the person at this machine already has through any file
//! dialog, and it is defensible only because the listener binds loopback
//! ([`crate::server::bind_loopback`]).

use std::net::TcpStream;
use std::path::PathBuf;

use crate::session::unsupported_reason;
use crate::{http, recent};

/// Extensions this viewer offers to open, lowercase, no dot.
///
/// All four are PresentationML packages the engine's own `Engine::open`
/// accepts as OPC zips. `.ppt` (the pre-2007 binary format) is deliberately
/// absent: this engine reads OOXML, and listing a file it will certainly
/// refuse would be an invitation to a confusing error rather than a
/// convenience.
pub(crate) const DECK_EXTENSIONS: &[&str] = &["pptx", "pptm", "ppsx", "potx"];

pub(crate) fn is_deck_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    DECK_EXTENSIONS
        .iter()
        .any(|ext| lower.len() > ext.len() + 1 && lower.ends_with(&format!(".{ext}")))
}

/// The places a person actually keeps decks, as absolute paths that exist.
///
/// Derived from the environment rather than hardcoded: `USERPROFILE` on
/// Windows, `HOME` elsewhere, plus the process's own working directory, plus
/// every fixed drive root the OS admits to. Anything that does not resolve
/// to a real directory is dropped, so the page never offers a shortcut that
/// dead-ends.
fn browse_roots() -> Vec<(String, String)> {
    let mut roots: Vec<(String, String)> = Vec::new();

    let mut push = |label: &str, path: PathBuf| {
        if path.is_dir() {
            let shown = path.to_string_lossy().to_string();
            if !roots.iter().any(|(_, p)| p == &shown) {
                roots.push((label.to_string(), shown));
            }
        }
    };

    if let Ok(cwd) = std::env::current_dir() {
        push("Working directory", cwd);
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from);
    if let Some(home) = home {
        push("Home", home.clone());
        for sub in ["Desktop", "Documents", "Downloads", "OneDrive"] {
            push(sub, home.join(sub));
        }
    }

    // Windows drive letters. `is_dir` on a letter with no volume mounted is
    // a cheap `false`, so probing the alphabet costs nothing measurable and
    // avoids a platform API this crate has no dependency for.
    let mut any_drive = false;
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let path = PathBuf::from(&root);
        if path.is_dir() {
            any_drive = true;
            push(&root, path);
        }
    }

    // POSIX: the filesystem root, so a non-Windows host is not left with
    // only `$HOME` reachable. Skipped when drive letters were found,
    // because on Windows `Path::new("/")` resolves to the *current* drive's
    // root -- a second, differently-labelled row for a place the letter
    // rows already list, which is exactly the kind of near-duplicate that
    // makes a picker feel untrustworthy.
    if !any_drive {
        push("/", PathBuf::from("/"));
    }

    roots
}

/// Strip Windows' verbatim path prefix for display.
///
/// `Path::canonicalize` returns `\\?\C:\dir` on Windows -- a form no file dialog
/// shows and that some APIs then refuse. Stripping it needs two cases, not
/// one: a UNC path canonicalizes to `\\?\UNC\server\share`, and removing
/// only the leading `\\?\` would leave `UNC\server\share` -- a string that
/// is not a path at all, so browsing a network share would dead-end on its
/// first click. The UNC form is restored to its `\\server\share` spelling.
pub(crate) fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    raw.strip_prefix(r"\\?\").unwrap_or(raw).to_string()
}

/// `GET /api/browse?path=<dir>` -> the directories and decks inside `path`.
///
/// **Scope, stated rather than implied.** This lists names and sizes; it
/// opens nothing, reads no file contents, and follows no symlink it did not
/// get from `read_dir`. It is reachable only from the loopback listener
/// VV-INV-2 pins ([`bind_loopback`](crate::server::bind_loopback)), so its reach is the reach the person sitting
/// at this machine already has through any file dialog. That is the whole
/// justification -- it is a file picker for a local tool, not a remote
/// filesystem API, and it must not become one if this listener ever stops
/// being loopback-only.
///
/// An unreadable directory is reported as an `error` field *alongside* the
/// roots, not as an HTTP failure: a permission-denied folder is a normal
/// thing to click on while browsing, and the picker has to stay usable.
pub(crate) fn serve_browse(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let requested = request.query.get("path").map_or("", String::as_str).trim();
    http::respond(
        stream,
        200,
        "application/json",
        browse_json(requested).as_bytes(),
    )
}

/// The body [`serve_browse`] answers with: the roots, and -- when a folder
/// was `requested` -- that folder as it is shown and what it holds.
fn browse_json(requested: &str) -> String {
    let roots = json_array(&browse_roots(), |(label, path)| {
        format!(
            r#"{{"label":"{}","path":"{}"}}"#,
            http::json_escape(label),
            http::json_escape(path)
        )
    });
    let mut out = format!(r#"{{"browse_version":"0.1","roots":{roots}"#);

    if requested.is_empty() {
        out.push_str(r#","path":"","parent":null,"dirs":[],"decks":[],"others":[]}"#);
        return out;
    }

    let dir = PathBuf::from(requested);
    // Canonicalize so `..` in the typed path resolves before it is echoed
    // back as the breadcrumb the page will send on the next hop. Windows
    // canonical paths carry a `\\?\` prefix that no file dialog shows and
    // that some APIs then reject, so it is stripped for display only.
    let shown = match dir.canonicalize() {
        Ok(c) => strip_verbatim_prefix(&c.to_string_lossy()),
        Err(_) => requested.to_string(),
    };
    let parent = PathBuf::from(&shown)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .filter(|p| !p.is_empty());

    out.push_str(&format!(r#","path":"{}""#, http::json_escape(&shown)));
    match parent {
        Some(p) => out.push_str(&format!(r#","parent":"{}""#, http::json_escape(&p))),
        None => out.push_str(r#","parent":null"#),
    }

    match std::fs::read_dir(&shown) {
        Ok(entries) => out.push_str(&listing_json(&list_folder(entries))),
        Err(e) => out.push_str(&format!(
            r#","dirs":[],"decks":[],"others":[],"error":"{}"}}"#,
            http::json_escape(&format!("cannot list {shown:?}: {e}"))
        )),
    }
    out
}

/// What a folder holds, as the picker shows it: each list sorted by name.
#[derive(Default)]
struct Listing {
    /// Folders: name and full path.
    dirs: Vec<(String, String)>,
    /// Presentations this engine opens: name, full path and size in bytes.
    decks: Vec<(String, String, u64)>,
    /// Presentations in a format this engine does not read. Listed, greyed,
    /// with the reason -- because the alternative is a person staring at a
    /// folder they KNOW holds their slides and being shown nothing.
    others: Vec<(String, &'static str)>,
}

/// Sort a folder's entries into what the picker lists.
///
/// Collected then sorted: `read_dir` order is filesystem order, which is
/// neither stable nor alphabetical, and a picker whose rows move between
/// visits is a picker nobody trusts. `Vec` + `sort`, not a hashed
/// container -- this workspace's determinism lint bans those outright.
fn list_folder(entries: std::fs::ReadDir) -> Listing {
    let mut listing = Listing::default();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        // Dotfiles and Windows-hidden system folders are noise in a deck
        // picker; skipping the dot-prefixed ones is a display choice, and a
        // person who wants one can still type its path.
        if name.starts_with('.') {
            continue;
        }
        let full = entry.path().to_string_lossy().to_string();
        match entry.file_type() {
            Ok(t) if t.is_dir() => listing.dirs.push((name, full)),
            Ok(t) if t.is_file() && is_deck_name(&name) => {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                listing.decks.push((name, full, size));
            }
            Ok(t) if t.is_file() => {
                if let Some(why) = unsupported_reason(&name) {
                    listing.others.push((name, why));
                }
            }
            _ => {}
        }
    }
    listing.dirs.sort_by_key(|a| a.0.to_lowercase());
    listing.decks.sort_by_key(|a| a.0.to_lowercase());
    listing.others.sort_by_key(|a| a.0.to_lowercase());
    listing
}

/// The `dirs`, `decks` and `others` members of the browse reply, and the
/// brace that closes it.
fn listing_json(listing: &Listing) -> String {
    let dirs = json_array(&listing.dirs, |(name, path)| {
        format!(
            r#"{{"name":"{}","path":"{}"}}"#,
            http::json_escape(name),
            http::json_escape(path)
        )
    });
    let decks = json_array(&listing.decks, |(name, path, size)| {
        format!(
            r#"{{"name":"{}","path":"{}","size":{}}}"#,
            http::json_escape(name),
            http::json_escape(path),
            size
        )
    });
    let others = json_array(&listing.others, |(name, why)| {
        format!(
            r#"{{"name":"{}","why":"{}"}}"#,
            http::json_escape(name),
            http::json_escape(why)
        )
    });
    format!(r#","dirs":{dirs},"decks":{decks},"others":{others}}}"#)
}

/// `items` as a JSON array, each written by `one`.
fn json_array<T>(items: &[T], one: impl Fn(&T) -> String) -> String {
    let parts: Vec<String> = items.iter().map(one).collect();
    format!("[{}]", parts.join(","))
}

/// `GET /api/recent/thumb?key=<16 hex>` -> the picture kept for that
/// recent-list entry: **engine PNG bytes, exactly as [`serve_slide`](crate::render::serve_slide) sent
/// them the day they were rendered** (VV-INV-1 -- stored, never redrawn).
///
/// Addressed by [`recent::key_of`], not by path, so the request names
/// nothing but a 16-digit hex file inside the viewer's own data folder.
pub(crate) fn serve_recent_thumb(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let key = request.query.get("key").map_or("", String::as_str);
    let png = recent::data_dir().and_then(|dir| recent::thumb(&dir, key));
    match png {
        Some(png) => http::respond(stream, 200, "image/png", &png),
        None => http::respond(stream, 404, "text/plain; charset=utf-8", b"no picture"),
    }
}

/// `GET /api/recent` -> the recent list, newest first.
pub(crate) fn serve_recent_list(stream: &mut TcpStream) -> std::io::Result<()> {
    let body = recent::list_json(recent::data_dir().as_deref());
    http::respond(stream, 200, "application/json", body.as_bytes())
}

/// `POST /api/recent/remove` (body = an entry's key) -> the list without
/// it. A body that is not a key removes nothing.
pub(crate) fn serve_recent_remove(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let key = String::from_utf8_lossy(&request.body).trim().to_string();
    if let Some(dir) = recent::data_dir().filter(|_| recent::is_key(&key)) {
        recent::remove(&dir, &key);
    }
    serve_recent_list(stream)
}

/// `POST /api/recent/clear` -> the list, now empty. The presentations
/// themselves are not touched.
pub(crate) fn serve_recent_clear(stream: &mut TcpStream) -> std::io::Result<()> {
    if let Some(dir) = recent::data_dir() {
        recent::clear(&dir);
    }
    serve_recent_list(stream)
}
