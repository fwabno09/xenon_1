//! Version history over HTTP: the list of the open file's earlier
//! versions, a look at one of them, going back to one, and opening one as
//! a copy.
//!
//! **What a version looks like is the engine's to say.** A version is a
//! presentation file like any other, so its pictures are made the way the
//! open deck's are: an engine opened over its bytes, and that engine's PNG
//! sent verbatim (VV-INV-1). Nothing here draws a slide, and nothing here
//! reads inside a presentation.
//!
//! **A version is named by its number, never by a path.** The page sends
//! back the number a listing gave it; the copy it names is looked up among
//! the versions of the file that is open ([`versions::find`]), so these
//! routes cannot be pointed at any other file.
//!
//! **Going back loses nothing.** Before a version is put in the file's
//! place, what is open is written to the file if the file does not hold
//! it, and the file is then kept as a version of its own. The step back is
//! itself a step that can be taken back.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use xenon_core::engine::{Engine, RenderJob};

use crate::http;
use crate::rename::title_to_leaf;
use crate::render::THUMB_MAX_SCALE;
use crate::save::{fingerprint, save_over_own_file, write_over, NotSaved};
use crate::session::{
    deck_state_json, engine_over, remember, replace_open_deck, Session, SESSION, UNSAVED_PATH,
};
use crate::versions::{self, Version};

/// The version being looked at: the copy it is, an engine over it, and the
/// pictures that engine has drawn of it.
///
/// One at a time. A person looks at one version, an engine over a
/// presentation is not small, and the next version asked for takes this
/// one's place. Behind its own lock, which is never held while waiting for
/// the session.
struct Preview {
    of: PathBuf,
    engine: Engine,
    pictures: BTreeMap<(u32, u64), Vec<u8>>,
    held: usize,
}

static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);

/// How many bytes of pictures of the version being looked at are kept.
const MAX_PREVIEW_BYTES: usize = 64 * 1024 * 1024;

/// Small pictures of versions' first slides, as the engine drew them, by
/// the copy each is of and the scale asked for. A copy never changes once
/// it is kept, so a picture of it stays true; the list is drawn from here
/// the second time it is opened.
static THUMBS: Mutex<BTreeMap<String, Vec<u8>>> = Mutex::new(BTreeMap::new());

/// How many of those small pictures are kept before starting again.
const MAX_THUMBS: usize = 120;

/// Why a request was not done: the status and the JSON body that says so.
type Refusal = (u16, String);

/// A refusal in words, with a flag for the page to act on (`""` for none).
fn words(status: u16, why: &str, flag: &str) -> Refusal {
    let flag = if flag.is_empty() {
        String::new()
    } else {
        format!(r#","{flag}":true"#)
    };
    (
        status,
        format!(r#"{{"error":"{}"{flag}}}"#, http::json_escape(why)),
    )
}

fn poisoned() -> Refusal {
    words(500, "session lock poisoned", "")
}

fn no_deck() -> Refusal {
    words(400, "no deck open", "")
}

fn no_file() -> Refusal {
    words(409, "this presentation has no file yet", "choose")
}

fn gone() -> Refusal {
    words(404, "that version is no longer kept", "gone")
}

fn changed() -> Refusal {
    words(
        409,
        "the file has been changed by another program since it was opened here",
        "changed",
    )
}

fn refuse(stream: &mut TcpStream, (status, body): &Refusal) -> std::io::Result<()> {
    http::respond(stream, *status, "application/json", body.as_bytes())
}

/// The number of a version, as the page sends it back.
fn version_id(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 12 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn bad_number() -> Refusal {
    words(400, "v must be the number of a version", "")
}

/// Where the open presentation's file is; `None` for one with no file yet.
fn open_file() -> Result<Option<PathBuf>, Refusal> {
    let guard = SESSION.lock().map_err(|_| poisoned())?;
    let session = guard.as_ref().ok_or_else(no_deck)?;
    Ok((session.path != UNSAVED_PATH).then(|| PathBuf::from(&session.path)))
}

/// The version of the open file that a request names with `v`.
fn wanted(request: &http::Request) -> Result<Version, Refusal> {
    let id = request
        .query
        .get("v")
        .and_then(|raw| version_id(raw))
        .ok_or_else(bad_number)?;
    let path = open_file()?.ok_or_else(no_file)?;
    versions::find(&path, id).ok_or_else(gone)
}

/// `GET /api/versions` -> the earlier versions kept of the open
/// presentation's file, newest first:
/// `{"has_file":bool,"every_min":n,"keeps":n,"versions":[{"v":n,"when":unix,"bytes":n}]}`.
/// `v` is what the other routes are asked with; `when` is when the file
/// was as that version has it. A presentation with no file yet has none.
pub(crate) fn serve_versions(stream: &mut TcpStream) -> std::io::Result<()> {
    let path = match open_file() {
        Ok(path) => path,
        Err(refusal) => return refuse(stream, &refusal),
    };
    let rows: Vec<String> = path
        .as_deref()
        .map(versions::list_for)
        .unwrap_or_default()
        .iter()
        .map(|v| format!(r#"{{"v":{},"when":{},"bytes":{}}}"#, v.id, v.when, v.bytes))
        .collect();
    let body = format!(
        r#"{{"has_file":{},"every_min":{},"keeps":{},"versions":[{}]}}"#,
        path.is_some(),
        versions::KEEP_EVERY_SECS / 60,
        versions::MAX_PER_FILE,
        rows.join(",")
    );
    http::respond(stream, 200, "application/json", body.as_bytes())
}

/// Run `with` on the version being looked at, opening `version` first
/// unless it is that one already.
fn with_preview<T>(version: &Version, with: impl FnOnce(&mut Preview) -> T) -> Result<T, Refusal> {
    let mut slot = PREVIEW
        .lock()
        .map_err(|_| words(500, "the preview lock was poisoned by an earlier panic", ""))?;
    if !matches!(slot.as_ref(), Some(p) if p.of == version.path) {
        // The one that was being looked at goes first: two engines are
        // not held for the length of an open.
        *slot = None;
        let (_, engine) = opened(version)?;
        *slot = Some(Preview {
            of: version.path.clone(),
            engine,
            pictures: BTreeMap::new(),
            held: 0,
        });
    }
    slot.as_mut()
        .map(with)
        .ok_or_else(|| words(500, "no version is open", ""))
}

/// The bytes of a version and an engine over them. A copy that the engine
/// will not open is said to be so here, before anything is changed.
fn opened(version: &Version) -> Result<(Vec<u8>, Engine), Refusal> {
    let bytes = std::fs::read(&version.path)
        .map_err(|e| words(400, &format!("that version cannot be read: {e}"), ""))?;
    let engine = engine_over(&bytes)
        .map_err(|e| words(400, &format!("that version cannot be opened: {e}"), ""))?;
    Ok((bytes, engine))
}

/// Stop holding the version that was being looked at.
fn forget_preview() {
    if let Ok(mut slot) = PREVIEW.lock() {
        *slot = None;
    }
}

/// `GET /api/version?v=<number>` -> what the page needs to show a
/// version: `{"v":n,"when":unix,"slide_count":n,"slide_cx_emu":n,"slide_cy_emu":n}`,
/// each number the engine's own over that version's bytes.
pub(crate) fn serve_version_info(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let answered = wanted(request).and_then(|version| {
        let (count, (cx, cy)) = with_preview(&version, |p| {
            (p.engine.slide_count(), p.engine.slide_size_emu())
        })?;
        Ok(format!(
            r#"{{"v":{},"when":{},"slide_count":{count},"slide_cx_emu":{cx},"slide_cy_emu":{cy}}}"#,
            version.id, version.when
        ))
    });
    match answered {
        Ok(body) => http::respond(stream, 200, "application/json", body.as_bytes()),
        Err(refusal) => refuse(stream, &refusal),
    }
}

/// `GET /api/version/slide?v=<number>&n=<0-based>&scale=<f>` -> **engine
/// PNG bytes, verbatim**, of slide `n` of that version: the same contract
/// as [`serve_slide`](crate::render::serve_slide), over a different file's
/// bytes. A slide that cannot be drawn is the engine's own error record,
/// never a picture made here.
pub(crate) fn serve_version_slide(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let n: u32 = request
        .query
        .get("n")
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(0);
    let scale = request
        .query
        .get("scale")
        .and_then(|raw| raw.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0);
    let drawn = wanted(request).and_then(|version| {
        if n == 0 && scale <= THUMB_MAX_SCALE {
            small_picture(&version, scale)
        } else {
            large_picture(&version, n, scale)
        }
    });
    match drawn {
        Ok(png) => http::respond(stream, 200, "image/png", &png),
        Err(refusal) => refuse(stream, &refusal),
    }
}

/// The first slide of a version, small: what the list shows beside each
/// date. Drawn by an engine of its own, so a list of thirty is drawn side
/// by side and none of them takes the place of the version being looked
/// at.
fn small_picture(version: &Version, scale: f64) -> Result<Vec<u8>, Refusal> {
    let key = format!(
        "{}|{}|{}",
        version.path.display(),
        version.bytes,
        scale.to_bits()
    );
    let kept = THUMBS.lock().ok().and_then(|t| t.get(&key).cloned());
    if let Some(png) = kept {
        return Ok(png);
    }
    let (_, engine) = opened(version)?;
    let png = engine
        .render_job(0, &format!(r#"{{"scale":{scale}}}"#))
        .and_then(|job| job.run())
        .map_err(|e| (400, e.record().to_string()))?;
    if let Ok(mut thumbs) = THUMBS.lock() {
        if thumbs.len() >= MAX_THUMBS {
            thumbs.clear();
        }
        thumbs.insert(key, png.clone());
    }
    Ok(png)
}

/// A picture of the version being looked at: drawn off the preview's
/// lock, as the open deck's pictures are drawn off the session's, and
/// kept for as long as that version is the one being looked at.
fn large_picture(version: &Version, n: u32, scale: f64) -> Result<Vec<u8>, Refusal> {
    enum Got {
        Have(Vec<u8>),
        Draw(RenderJob),
    }
    let key = (n, scale.to_bits());
    let opts = format!(r#"{{"scale":{scale}}}"#);
    let got = with_preview(version, |p| match p.pictures.get(&key) {
        Some(png) => Ok(Got::Have(png.clone())),
        None => p.engine.render_job(n, &opts).map(Got::Draw),
    })?
    .map_err(|e| (400, e.record().to_string()))?;
    let job = match got {
        Got::Have(png) => return Ok(png),
        Got::Draw(job) => job,
    };
    let png = job.run().map_err(|e| (400, e.record().to_string()))?;
    if let Ok(mut slot) = PREVIEW.lock() {
        if let Some(p) = slot.as_mut().filter(|p| p.of == version.path) {
            if p.held.saturating_add(png.len()) > MAX_PREVIEW_BYTES {
                p.pictures.clear();
                p.held = 0;
            }
            p.held = p.held.saturating_add(png.len());
            if let Some(old) = p.pictures.insert(key, png.clone()) {
                p.held = p.held.saturating_sub(old.len());
            }
        }
    }
    Ok(png)
}

/// `POST /api/version/done` -> the page has stopped looking at versions:
/// the engine over the last one looked at, and its pictures, are let go.
pub(crate) fn serve_version_done(stream: &mut TcpStream) -> std::io::Result<()> {
    forget_preview();
    http::respond(stream, 200, "application/json", br#"{"ok":true}"#)
}

fn not_saved(why: NotSaved) -> Refusal {
    match why {
        NotSaved::NoFile => no_file(),
        NotSaved::Changed => changed(),
        NotSaved::Engine(record) => (400, record),
        NotSaved::Failed(why) => words(400, &why, ""),
    }
}

/// Before the open deck gives way to a version: the file is made to hold
/// what is open, so that keeping the file keeps it.
///
/// What is open is written to the file when the file does not hold it
/// (edits not yet saved, or the file is gone). A file that another program
/// has changed since this session last read or wrote it is refused: its
/// work is neither replaced nor mistaken for this session's.
fn settle(session: &mut Session, path: &Path) -> Result<(), Refusal> {
    if !path.is_file() || (session.edited && !session.saved) {
        return save_over_own_file(session, false)
            .map(drop)
            .map_err(not_saved);
    }
    match std::fs::read(path) {
        Ok(now) if session.on_disk != Some(fingerprint(&now)) => Err(changed()),
        _ => Ok(()),
    }
}

/// `POST /api/version/restore` with a version's number as the body ->
/// that version becomes the presentation: its bytes are put in the file's
/// place, whole or not at all, and opened. Replies the deck state, as
/// opening a file does.
///
/// **What was there stays in the list.** See [`restore`].
pub(crate) fn serve_version_restore(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let done = version_id(&String::from_utf8_lossy(&request.body))
        .ok_or_else(bad_number)
        .and_then(restore);
    match done {
        Ok(()) => {
            forget_preview();
            http::respond(
                stream,
                200,
                "application/json",
                deck_state_json().as_bytes(),
            )
        }
        Err(refusal) => refuse(stream, &refusal),
    }
}

/// Put version `id` of the open file in the file's place and open it.
///
/// In this order, under the session's lock from first to last so that no
/// edit or save can land in between: the version is read and opened (a
/// copy the engine will not open changes nothing); what is open is
/// written to the file if the file does not hold it ([`settle`]); the file
/// is kept as a version ([`versions::keep`]) -- without that copy the file
/// is not touched; the version's bytes go in whole or not at all
/// ([`write_over`]); and the engine over them takes the open deck's place.
///
/// Undo does not reach back across this: the deck that is open afterwards
/// is the version, as opened. The way back is the list.
fn restore(id: u64) -> Result<(), Refusal> {
    let mut guard = SESSION.lock().map_err(|_| poisoned())?;
    let session = guard.as_mut().ok_or_else(no_deck)?;
    if session.path == UNSAVED_PATH {
        return Err(no_file());
    }
    let target = session.path.clone();
    let path = PathBuf::from(&target);
    let version = versions::find(&path, id).ok_or_else(gone)?;
    let (bytes, engine) = opened(&version)?;
    settle(session, &path)?;
    versions::keep(&path).map_err(|why| words(400, &why, ""))?;
    write_over(&path, &bytes).map_err(|why| words(400, &why, ""))?;
    let slides = replace_open_deck(
        &mut guard,
        target.clone(),
        engine,
        Some(fingerprint(&bytes)),
    );
    if let Some(session) = guard.as_mut() {
        session.kept_a_version();
    }
    drop(guard);
    remember(&target, slides, true);
    Ok(())
}

/// `POST /api/version/copy?v=<number>` with the copy's name as the body
/// -> that version, written to a new file beside the presentation and
/// opened; the presentation's own file is left as it is. Replies the deck
/// state, as opening a file does.
///
/// **Never replaces a file.** A name already taken in that folder gets
/// " (2)", " (3)" and so on, and the file is made with `create_new`.
pub(crate) fn serve_version_copy(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let name = String::from_utf8_lossy(&request.body);
    let done = request
        .query
        .get("v")
        .and_then(|raw| version_id(raw))
        .ok_or_else(bad_number)
        .and_then(|id| copy_out(id, &name));
    match done {
        Ok(()) => {
            forget_preview();
            http::respond(
                stream,
                200,
                "application/json",
                deck_state_json().as_bytes(),
            )
        }
        Err(refusal) => refuse(stream, &refusal),
    }
}

/// Write version `id` of the open file to a new file called `name` beside
/// it, and open that.
///
/// What is open is left behind, so edits not yet saved are written to its
/// file first, as saving automatically would have a moment later. The new
/// file starts a history of its own: the first save over it keeps it as it
/// was made.
fn copy_out(id: u64, name: &str) -> Result<(), Refusal> {
    let mut guard = SESSION.lock().map_err(|_| poisoned())?;
    let session = guard.as_mut().ok_or_else(no_deck)?;
    if session.path == UNSAVED_PATH {
        return Err(no_file());
    }
    let path = PathBuf::from(&session.path);
    let version = versions::find(&path, id).ok_or_else(gone)?;
    let leaf = title_to_leaf(name).map_err(|why| words(400, &why, ""))?;
    let (bytes, engine) = opened(&version)?;
    if session.edited && !session.saved {
        save_over_own_file(session, false).map_err(not_saved)?;
    }
    let target = write_beside(&path, &leaf, &bytes)?
        .to_string_lossy()
        .into_owned();
    let slides = replace_open_deck(
        &mut guard,
        target.clone(),
        engine,
        Some(fingerprint(&bytes)),
    );
    drop(guard);
    remember(&target, slides, true);
    Ok(())
}

/// Write `bytes` to a new file called `leaf` (with `original`'s
/// extension) in `original`'s folder, and say where it went. A name that
/// is taken is never replaced: the next free " (n)" is used.
fn write_beside(original: &Path, leaf: &str, bytes: &[u8]) -> Result<PathBuf, Refusal> {
    let ext = original
        .extension()
        .map_or_else(|| "pptx".to_string(), |e| e.to_string_lossy().into_owned());
    for nth in 1..=99_u32 {
        let name = if nth == 1 {
            format!("{leaf}.{ext}")
        } else {
            format!("{leaf} ({nth}).{ext}")
        };
        let target = original.with_file_name(name);
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target);
        match made {
            Ok(mut file) => {
                return match file.write_all(bytes).and_then(|()| file.flush()) {
                    Ok(()) => Ok(target),
                    Err(e) => {
                        drop(file);
                        let _ = std::fs::remove_file(&target);
                        Err(words(
                            400,
                            &format!("the copy could not be written: {e}"),
                            "",
                        ))
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(words(400, &format!("the copy could not be made: {e}"), "")),
        }
    }
    Err(words(
        409,
        "there are already many files with that name in the folder; choose another name",
        "exists",
    ))
}
