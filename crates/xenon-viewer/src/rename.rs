//! Renaming the open presentation from its name at the top of the page.

use std::net::TcpStream;
use std::path::PathBuf;

use crate::session::{remember, SESSION, UNSAVED_PATH};
use crate::{http, recent, versions};

/// `raw` as a file name for a presentation, without its extension -- or,
/// in words a person can act on, why it cannot be one.
pub(crate) fn title_to_leaf(raw: &str) -> Result<String, String> {
    let mut title = raw.trim().to_string();
    if title.to_ascii_lowercase().ends_with(".pptx") {
        title.truncate(title.len() - 5);
    }
    // Windows drops trailing dots and spaces from a name without saying so.
    let title = title.trim_end_matches(['.', ' ']).trim().to_string();
    if title.is_empty() {
        return Err("A presentation needs a name".to_string());
    }
    if title.chars().count() > 150 {
        return Err("That name is too long: keep it under 150 letters".to_string());
    }
    if let Some(c) = title
        .chars()
        .find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control())
    {
        let shown = if c.is_control() {
            "control characters".to_string()
        } else {
            c.to_string()
        };
        return Err(format!("A file name cannot contain {shown}"));
    }
    let upper = title
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err(format!(
            "{title} is a name Windows keeps for itself; choose another"
        ));
    }
    Ok(title)
}

/// `POST /api/rename` with the new title as the body: renames the
/// presentation, as Google Slides does from the name at the top. A deck
/// with a file has the file renamed where it is (keeping its extension),
/// and saves go to the new name from then on; a file of that name already
/// there is never replaced. A deck with no file keeps the name for its
/// first save. The file's earlier versions follow it to its new name
/// ([`versions::follow_rename`]). Replies `{"title":..,"path":..}`.
pub(crate) fn serve_rename(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let title = match title_to_leaf(&String::from_utf8_lossy(&request.body)) {
        Ok(t) => t,
        Err(why) => {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            return http::respond(stream, 400, "application/json", body.as_bytes());
        }
    };
    let mut guard = match SESSION.lock() {
        Ok(g) => g,
        Err(_) => {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"session lock poisoned"}"#,
            )
        }
    };
    let Some(session) = guard.as_mut() else {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"no deck open"}"#,
        );
    };
    let reply = |title: &str, path: &str| {
        format!(
            r#"{{"title":"{}","path":"{}"}}"#,
            http::json_escape(title),
            http::json_escape(path)
        )
    };
    if session.path == UNSAVED_PATH {
        session.title = Some(title.clone());
        let body = reply(&title, UNSAVED_PATH);
        return http::respond(stream, 200, "application/json", body.as_bytes());
    }
    let old = PathBuf::from(&session.path);
    let ext = old
        .extension()
        .map_or_else(|| "pptx".to_string(), |e| e.to_string_lossy().into_owned());
    let new = old.with_file_name(format!("{title}.{ext}"));
    let (old_s, new_s) = (
        old.to_string_lossy().into_owned(),
        new.to_string_lossy().into_owned(),
    );
    if new_s == old_s {
        let body = reply(&title, &old_s);
        return http::respond(stream, 200, "application/json", body.as_bytes());
    }
    // Only the case of a letter changing is the same file on Windows.
    let same_file = cfg!(windows) && new_s.eq_ignore_ascii_case(&old_s);
    if new.exists() && !same_file {
        let why = format!(
            "There is already a file called {} in that folder; choose another name",
            new.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        );
        let body = format!(r#"{{"error":"{}","exists":true}}"#, http::json_escape(&why));
        return http::respond(stream, 409, "application/json", body.as_bytes());
    }
    // Asked before the file moves: its versions are filed under its path,
    // and the recent list knows it by its resolved path, which can be
    // resolved only while the file is there.
    let filed_under = versions::owner_of(&old);
    let listed_as = recent::normalise(&old_s);
    if old.exists() {
        if let Err(e) = std::fs::rename(&old, &new) {
            let held = e.kind() == std::io::ErrorKind::PermissionDenied
                || matches!(e.raw_os_error(), Some(5 | 32 | 33));
            let why = if held {
                "It could not be renamed: the file is open in another program (PowerPoint?) or read-only. Close it there and try again.".to_string()
            } else {
                format!("It could not be renamed: {e}")
            };
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            return http::respond(stream, 400, "application/json", body.as_bytes());
        }
    }
    session.path.clone_from(&new_s);
    let slides = session.engine.slide_count();
    versions::follow_rename(&filed_under, &new);
    drop(guard);
    // The recent list follows the file to its new name.
    if let Some(dir) = recent::data_dir() {
        recent::remove(&dir, &recent::key_of(&listed_as));
        recent::remove(&dir, &recent::key_of(&old_s));
    }
    remember(&new_s, slides, true);
    let body = reply(&title, &new_s);
    http::respond(stream, 200, "application/json", body.as_bytes())
}
