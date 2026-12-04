//! Writing the open document to a file: staging one serialize, saving a
//! copy, and saving over the deck's own file (Ctrl+S and saving
//! automatically), which first keeps the file as it was as a version
//! ([`crate::versions`]).

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::http;
use crate::recent;
use crate::render::{RENDER_CACHE, THUMB_MAX_SCALE};
use crate::session::{remember, Session, SESSION, UNSAVED_PATH};
use crate::versions;

/// Write `bytes` over `path`: to a temporary file beside it first, then
/// renamed over, so a failure part-way leaves the file as it was. The
/// error is in words a person can act on.
pub(crate) fn write_over(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let name = path.file_name().map_or_else(
        || "presentation".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    let temp = path.with_file_name(format!(".{name}.xenon-saving"));
    std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        // Windows: 5 access denied (read-only), 32 sharing violation and
        // 33 lock violation (open in PowerPoint).
        let held = e.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(e.raw_os_error(), Some(5 | 32 | 33));
        if held {
            format!("{name} could not be saved: it is open in another program (PowerPoint?) or read-only. Close it there and press Ctrl+S again.")
        } else {
            format!("{name} could not be saved: {e}")
        }
    })
}

/// A cheap identity for file contents, to tell "the file is as this session
/// left it" from "something else has written to it since". Not a security
/// check: nobody is assumed to be forging collisions against themselves.
pub(crate) fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// The most recent [`Engine::serialize`](xenon_core::engine::Engine::serialize) output, held between the two halves
/// of a save.
///
/// **Why staged rather than serialized per request.** `serialize` returns
/// *two* things a save needs -- the package bytes and App. L's loss summary
/// -- and a browser download is a navigation, not a `fetch`, so it cannot
/// read a JSON body alongside a binary one. Serializing twice (once to
/// report loss, once to hand over bytes) would risk reporting a summary for
/// a document that changed between the calls. One call, one pair, held here.
static SAVED: Mutex<Option<(Vec<u8>, String)>> = Mutex::new(None);

/// `POST /api/save` -> `{"bytes":N,"loss":<engine loss summary, verbatim>}`,
/// and stages the package bytes for [`serve_save_bytes`].
///
/// The `loss` value is [`Engine::serialize`](xenon_core::engine::Engine::serialize)'s own second return value
/// inlined unparsed. A viewer that summarized the loss summary would be
/// deciding on a user's behalf which losses matter, which is precisely the
/// judgement App. L C.2 puts in the engine's hands.
pub(crate) fn serve_save(stream: &mut TcpStream) -> std::io::Result<()> {
    let serialized = {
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
        let serialized = session.engine.serialize();
        session.staged = serialized.is_ok();
        serialized
    };

    match serialized {
        Ok((bytes, loss)) => {
            let len = bytes.len();
            match SAVED.lock() {
                Ok(mut slot) => *slot = Some((bytes, loss.clone())),
                Err(_) => {
                    return http::respond(
                        stream,
                        500,
                        "application/json",
                        br#"{"error":"save staging lock poisoned"}"#,
                    )
                }
            }
            let body = format!(r#"{{"bytes":{len},"loss":{loss}}}"#);
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// `GET /api/save/bytes?name=<filename>` -> the staged package, as a
/// download.
///
/// 400 rather than a silent re-serialize when nothing is staged: a download
/// that quietly produced *a* file rather than *the* file the user was just
/// shown a loss summary for would be the worse failure.
pub(crate) fn serve_save_bytes(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let staged = match SAVED.lock() {
        Ok(slot) => slot.as_ref().map(|(bytes, _)| bytes.clone()),
        Err(_) => {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"save staging lock poisoned"}"#,
            )
        }
    };
    let Some(bytes) = staged else {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"nothing staged: POST /api/save first"}"#,
        );
    };

    // The filename is sanitized to a leaf here, not trusted: a `name` of
    // `../x` would otherwise become a `Content-Disposition` some clients
    // resolve against the download directory.
    let raw = request
        .query
        .get("name")
        .map_or("edited.pptx", String::as_str);
    let leaf: String = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("edited.pptx")
        .chars()
        .filter(|c| !matches!(c, '"' | ':' | '*' | '?' | '<' | '>' | '|'))
        .collect();
    let name = if leaf.trim().is_empty() {
        "edited.pptx".to_string()
    } else {
        leaf
    };

    // **Two filename parameters, because one of them cannot carry the name.**
    // `http::respond_with` strips every non-printable-ASCII byte from a
    // header value (a CR or LF there would split the response), so a deck
    // called "Prasentation.pptx" with an umlaut -- or any name in a
    // non-Latin script -- would arrive with those characters silently
    // gone, which is what makes it a defect rather than a limitation.
    // RFC 6266/5987's `filename*` carries the real name percent-encoded as
    // UTF-8, which survives that filter intact; the plain parameter stays
    // as the ASCII fallback the RFC prescribes for clients that do not
    // read `filename*`. Both are sent, `filename*` last, because RFC 6266
    // section 4.3 has a client that understands both prefer it.
    let ascii_fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let disposition = format!(
        "attachment; filename=\"{ascii_fallback}\"; filename*=UTF-8''{}",
        rfc5987_encode(&name)
    );

    http::respond_with(
        stream,
        200,
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &[("Content-Disposition", disposition)],
        &bytes,
    )
}

/// Percent-encode `raw` for an RFC 5987 `ext-value`.
///
/// Deliberately narrower than the RFC's own `attr-char` set: over-encoding
/// an ext-value is always valid and under-encoding is not, and the cost of
/// the conservative choice is a few extra bytes in one header.
fn rfc5987_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `POST /api/save/to` (body = an absolute path) -> writes the staged
/// package there.
///
/// **This never overwrites unasked.** An existing destination is a 409
/// with the path named and `"exists":true`. Only `?replace=1` -- which the
/// page sends after asking "Replace it?" -- writes over it: the old file
/// is first kept as a version of it ([`versions::keep`]), the
/// new one goes in whole or not at all ([`write_over`]), and the replaced
/// file becomes this deck's own, where Ctrl+S and saving automatically
/// write from then on.
pub(crate) fn serve_save_to(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let target = String::from_utf8_lossy(&request.body).trim().to_string();
    if target.is_empty() {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"no destination path given"}"#,
        );
    }

    let staged = match SAVED.lock() {
        Ok(slot) => slot.as_ref().map(|(bytes, _)| bytes.clone()),
        Err(_) => {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"save staging lock poisoned"}"#,
            )
        }
    };
    let Some(bytes) = staged else {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"nothing staged: POST /api/save first"}"#,
        );
    };

    let path = PathBuf::from(&target);
    let replace = request.query.get("replace").is_some_and(|v| v == "1");
    if path.exists() && !replace {
        let body = format!(
            r#"{{"error":"{}","exists":true}}"#,
            http::json_escape(&format!(
                "{target} already exists; choose a new filename, or replace it"
            ))
        );
        return http::respond(stream, 409, "application/json", body.as_bytes());
    }
    let written = if path.exists() {
        replace_file(&path, &target, &bytes)
    } else {
        write_new_file(&path, &target, &bytes)
    };
    match written {
        Ok(body) => http::respond(stream, 200, "application/json", body.as_bytes()),
        Err(why) => {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            http::respond(stream, 400, "application/json", body.as_bytes())
        }
    }
}

/// Replace a file the person named, after the page asked them: the old one
/// is kept as a version of it, the new one goes in whole or not at all,
/// and from now on it is this deck's file. The reply body, or why not.
fn replace_file(path: &std::path::Path, target: &str, bytes: &[u8]) -> Result<String, String> {
    versions::keep(path).and_then(|_| write_over(path, bytes))?;
    let slides = match SESSION.lock() {
        Ok(mut guard) => guard.as_mut().map(|session| {
            session.saved = session.staged;
            if session.staged {
                session.path = target.to_string();
                session.on_disk = Some(fingerprint(bytes));
                session.kept_a_version();
            }
            session.engine.slide_count()
        }),
        Err(_) => None,
    };
    if let Some(n) = slides {
        remember(target, n, true);
    }
    Ok(format!(
        r#"{{"written":"{}","bytes":{},"replaced":true}}"#,
        http::json_escape(target),
        bytes.len()
    ))
}

/// Write the staged bytes where there was no file. The reply body, or why
/// not.
fn write_new_file(path: &std::path::Path, target: &str, bytes: &[u8]) -> Result<String, String> {
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {target:?}: {e}"))?;
    if let Ok(mut guard) = SESSION.lock() {
        if let Some(session) = guard.as_mut() {
            session.saved = session.staged;
            // A deck that had no file now has one: this is where
            // Ctrl+S saves it from here on ("Save as").
            if session.path == UNSAVED_PATH && session.staged {
                session.path = target.to_string();
                session.on_disk = Some(fingerprint(bytes));
                // Nothing was there before: nothing to keep.
                session.kept_a_version();
            }
        }
    }
    remember_saved_copy(target);
    Ok(format!(
        r#"{{"written":"{}","bytes":{}}}"#,
        http::json_escape(target),
        bytes.len()
    ))
}

/// Put a copy just written on the recent list, with its picture.
///
/// A file written here is a file this person made here: it belongs on the
/// start page as much as one they opened. Its picture is the small
/// first-slide render already in the cache, if there is one -- the cache is
/// emptied by every edit, so whatever it holds shows the document that was
/// just saved.
fn remember_saved_copy(target: &str) {
    let slides = SESSION
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|s| s.engine.slide_count()));
    let Some(key) = slides.and_then(|n| remember(target, n, false)) else {
        return;
    };
    let cached = RENDER_CACHE.lock().ok().and_then(|cache| {
        cache.as_ref().and_then(|c| {
            c.entries
                .iter()
                .find(|((slide, bits), _)| *slide == 0 && f64::from_bits(*bits) <= THUMB_MAX_SCALE)
                .map(|(_, png)| png.clone())
        })
    });
    if let (Some(png), Some(dir)) = (cached, recent::data_dir()) {
        recent::store_thumb(&dir, &key, &png);
    }
}

/// Why the document was not written over its own file.
pub(crate) enum NotSaved {
    /// It has no file yet: the page asks where.
    NoFile,
    /// Another program has written to the file since this session last
    /// read or wrote it, and nobody has said to replace that.
    Changed,
    /// The engine would not serialize: its own error record.
    Engine(String),
    /// The version could not be kept, or the file could not be written:
    /// why, in words.
    Failed(String),
}

/// Write the document as it is now over the file it was opened from, and
/// say where that is and how many bytes went there.
///
/// **A version is kept first** ([`versions::keep`]): the file as it was
/// before this session first wrote over it, and whatever another program
/// has written there when the person says to replace that -- without
/// those copies the file is not written over at all -- and then the file
/// as it stands, whenever [`versions::KEEP_EVERY_SECS`] have passed since
/// the last one. Saving automatically, every few seconds, therefore costs
/// neither the version that was there when the person started nor more
/// than ten minutes of the way back. A copy of the ten-minute kind that
/// cannot be made does not stop the save: the work in hand matters more
/// than its history.
///
/// # Errors
/// [`NotSaved`]: no file, a file changed elsewhere (unless `replace`), an
/// engine refusal, or a failed copy or write. The file is then as it was.
pub(crate) fn save_over_own_file(
    session: &mut Session,
    replace: bool,
) -> Result<(String, usize), NotSaved> {
    if session.path == UNSAVED_PATH {
        return Err(NotSaved::NoFile);
    }
    let path = PathBuf::from(&session.path);
    // Whether the file holds something this session neither read nor
    // wrote: another program's work.
    let theirs = std::fs::read(&path).is_ok_and(|now| session.on_disk != Some(fingerprint(&now)));
    if theirs && !replace {
        return Err(NotSaved::Changed);
    }
    let (bytes, _loss) = session
        .engine
        .serialize()
        .map_err(|e| NotSaved::Engine(e.record().to_string()))?;
    if !session.backed_up || theirs {
        versions::keep(&path).map_err(NotSaved::Failed)?;
        session.kept_a_version();
    } else if recent::now_unix().saturating_sub(session.versions_at) >= versions::KEEP_EVERY_SECS {
        let _ = versions::keep(&path);
        session.kept_a_version();
    }
    write_over(&path, &bytes).map_err(NotSaved::Failed)?;
    session.on_disk = Some(fingerprint(&bytes));
    session.saved = true;
    Ok((session.path.clone(), bytes.len()))
}

/// `POST /api/save/here` -> the document as it is now, written over the
/// file it was opened from: what Ctrl+S does. A body of `replace` writes
/// even when the file has changed since.
///
/// **The one route that replaces a file, and only that file.** It takes no
/// path: the destination is the session's own, so it cannot be pointed at
/// anything else. The file as it was is kept as a version first
/// ([`save_over_own_file`]).
///
/// **Three guards.** A deck with no file yet is a 409 with `"choose":true`
/// (the page asks where). A file that no longer holds what this session
/// last read or wrote -- PowerPoint saved over it, say -- is a 409 with
/// `"changed":true` unless the body says `replace`, so nobody's work is
/// replaced unasked. And the write is to a temporary file beside it, then
/// a rename over the original, so a failure part-way (a full disk, a file
/// held open by another program) leaves the original as it was.
pub(crate) fn serve_save_here(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let replace = String::from_utf8_lossy(&request.body).trim() == "replace";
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
    let (target, len) = match save_over_own_file(session, replace) {
        Ok(done) => done,
        Err(NotSaved::NoFile) => {
            return http::respond(
                stream,
                409,
                "application/json",
                br#"{"error":"this presentation has no file yet","choose":true}"#,
            )
        }
        Err(NotSaved::Changed) => {
            return http::respond(
                stream,
                409,
                "application/json",
                br#"{"error":"the file has been changed by another program since it was opened here","changed":true}"#,
            )
        }
        Err(NotSaved::Engine(record)) => {
            return http::respond(stream, 400, "application/json", record.as_bytes())
        }
        Err(NotSaved::Failed(why)) => {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            return http::respond(stream, 400, "application/json", body.as_bytes());
        }
    };
    let slides = session.engine.slide_count();
    drop(guard);
    remember(&target, slides, true);
    let body = format!(
        r#"{{"written":"{}","bytes":{len}}}"#,
        http::json_escape(&target)
    );
    http::respond(stream, 200, "application/json", body.as_bytes())
}
