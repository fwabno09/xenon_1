//! The open presentation: the one [`Session`] this process holds, how one
//! is opened, replaced and closed, and what the page is told about it.
//!
//! Everything that can change which document is open goes through
//! [`adopt_session`] or [`close_session`], because both must first drop
//! every picture of the document that was open ([`invalidate_renders`]) and
//! then any verify job that described it.

use std::path::PathBuf;
use std::sync::Mutex;

use xenon_core::engine::{Blob, Engine};

use crate::render::{invalidate_renders, THUMB_WANTED};
use crate::save::fingerprint;
use crate::verify_job::VERIFY;
use crate::{http, recent};

/// A blank deck, compiled in, for "start a new presentation".
///
/// **Why an embedded template rather than building one in code.** A
/// `.pptx` is an OPC package: a content-type map, package and part
/// relationships, a presentation part, a slide master, a layout, a theme
/// and a slide, all cross-referencing each other by name and `r:id`.
/// `xenon-model` has no "mint an empty package" primitive -- every write
/// primitive it ships edits a package that already exists -- so a viewer
/// that synthesized one here would be writing a second, parallel package
/// builder in the layer least equipped to own it.
///
/// **Where these bytes came from.** `corpus/00_smoke/one-title.pptx` with
/// its single title shape removed, produced by this very engine
/// (`delete_shape` then `serialize`) rather than by hand or by
/// PowerPoint. So the template is a deck the engine itself wrote and can
/// re-read, and it inherits the corpus fixture's properties: 16:9
/// (`12192000 x 6858000` EMU), one empty slide, and -- the part that
/// matters for editing -- a layout carrying a `p:ph type="title"`
/// placeholder, so `add_title` works on a new deck instead of refusing it.
/// `corpus/00_smoke/minimal.pptx` was the other candidate and was rejected
/// for exactly that: its layout has no placeholders at all.
pub(crate) const BLANK_DECK: &[u8] = include_bytes!("../assets/blank.pptx");

/// What [`deck_state_json`] reports as the `path` of a deck that has never
/// been saved anywhere. Deliberately not a filename: there is no file, and
/// showing a plausible-looking one would invite a user to go looking for
/// it. The page shows this verbatim and the save sheet starts from a blank
/// destination when it is in force.
pub(crate) const UNSAVED_PATH: &str = "(new presentation)";

/// One open deck: the retained bytes, the engine over them, and where they
/// came from. The engine is rebuilt (not mutated) whenever a different
/// deck is opened, matching SPEC-09's "the viewer holds no document state
/// outside the worker (refresh = reopen)" stance.
///
/// **Holds no copy of anything the engine can answer.** It used to cache
/// `slide_count` and the slide size at open time, and that was correct
/// exactly as long as no mutation could change them. `add_slide` can, and
/// the first time it ran the page was told the deck still had one slide
/// while the engine held two -- the cached count had been silently stale
/// since the mutation surface first shipped, with no op able to expose it
/// until now. [`deck_state_json`] reads all three from the engine on every
/// request instead; a value with no copy cannot go out of date.
pub(crate) struct Session {
    pub(crate) path: String,
    pub(crate) engine: Engine,
    /// Whether transactions have been applied to this deck since it was
    /// opened (and not since undone wholesale by `reset_all`).
    ///
    /// This is not a copy of something the engine can answer -- the engine
    /// has no "is this document different from the file it came from" --
    /// and it is here because the PAGE cannot be trusted with it: the page
    /// can be closed and reopened while this process and its edits live
    /// on, and a fresh page that believed "nothing has changed" let those
    /// edits be discarded without a word.
    pub(crate) edited: bool,
    /// Whether the bytes staged for saving are this document as it is now.
    pub(crate) staged: bool,
    /// Whether the document as it is now has been written to a file: what
    /// decides if leaving it has to ask.
    pub(crate) saved: bool,
    /// What this session last read from or wrote to `path` ([`fingerprint`]),
    /// or `None` for a deck with no file. Saving over the file
    /// ([`serve_save_here`](crate::save::serve_save_here)) checks the file still holds this, so a change
    /// made to it by another program is asked about, not silently replaced.
    pub(crate) on_disk: Option<u64>,
    /// Whether the file at `path` was kept as a version before this session
    /// first wrote over it ([`versions::keep`](crate::versions::keep)).
    pub(crate) backed_up: bool,
    /// When this session last kept a version of the file (or first had
    /// nothing to keep), in seconds since the Unix epoch: another is kept
    /// once [`KEEP_EVERY_SECS`](crate::versions::KEEP_EVERY_SECS) have passed.
    pub(crate) versions_at: u64,
    /// The name given to a presentation that has no file yet, which its
    /// first save is named after. A deck with a file is named by its file.
    pub(crate) title: Option<String>,
}

/// Process-wide open deck, if any. `Engine`'s render/verify methods take
/// `&mut self`, so this `Mutex` is what serializes them now that the accept
/// loop is thread-per-connection (see [`serve_on`](crate::server::serve_on)).
///
/// **Lock order, one rule:** [`SESSION`] may be acquired *before* [`VERIFY`]
/// (the verify worker does exactly that, to publish its cancel handle while
/// it owns the engine; [`replace_open_deck`] does it to drop the report of
/// the deck it replaces). [`VERIFY`] is never held while acquiring
/// [`SESSION`], and neither is the render cache, so there is no cycle.
pub(crate) static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// The name a presentation goes by: its file's name without the
/// extension, or the name given to one that has no file yet.
fn deck_title(session: &Session) -> String {
    if session.path == UNSAVED_PATH {
        return session.title.clone().unwrap_or_default();
    }
    std::path::Path::new(&session.path)
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// What a new presentation starts as: the template's empty slide replaced
/// by a title slide, whose two boxes ask to be typed in.
///
/// The slide is the engine's own (`add_slide{layout}`, op set 0.27), made
/// the way "New slide" makes one, so the first slide of a deck lines up
/// with every title slide added to it later. The template's own slide goes
/// second, because the only slide of a deck cannot be deleted.
const FIRST_SLIDE: &str =
    r#"{"ops":[{"add_slide":{"layout":"title"}},{"delete_slide":{"slide":0}}]}"#;

impl Session {
    /// A deck just opened from `path`: nothing edited, nothing saved, no
    /// version of its file kept yet.
    fn opened(path: String, engine: Engine, on_disk: Option<u64>) -> Self {
        Session {
            path,
            engine,
            edited: false,
            staged: false,
            saved: false,
            on_disk,
            backed_up: false,
            versions_at: 0,
            title: None,
        }
    }

    /// A version of the file has just been kept, or there was nothing to
    /// keep: the next one is due [`KEEP_EVERY_SECS`](crate::versions::KEEP_EVERY_SECS) from now.
    pub(crate) fn kept_a_version(&mut self) {
        self.backed_up = true;
        self.versions_at = recent::now_unix();
    }
}

/// An engine over `bytes`, which it copies.
pub(crate) fn engine_over(bytes: &[u8]) -> Result<Engine, String> {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").map_err(|e| format!("{e}"))
}

/// Open the compiled-in [`BLANK_DECK`] as a new session, on a title slide
/// ([`FIRST_SLIDE`]).
///
/// Shares every line of [`open_deck`]'s publishing discipline through
/// [`adopt_session`] -- same render-cache generation bump, same stale
/// verify-job drop -- because a new deck invalidates exactly what a
/// different opened file does. The only difference is where the bytes came
/// from and what `path` the page is told.
///
/// **The session is opened from the bytes that have the title slide**, not
/// handed the engine that made it. Making the slide is an edit, and a deck
/// nobody has touched must not say it has one: there is nothing to undo
/// in a new presentation, and "discard all changes" brings back the title
/// slide, not the template's empty one.
///
/// # Errors
/// Only if the embedded template fails to open or to take its first slide,
/// which would mean the compiled-in bytes are not the package this build
/// expects -- a build-time mistake, not anything a user can cause. The
/// message says so rather than blaming the caller.
pub(crate) fn open_blank_deck() -> Result<u32, String> {
    let defect = |what: &str, why: String| {
        format!("the compiled-in blank template did not {what} ({why}); this is a build defect")
    };
    let mut template = engine_over(BLANK_DECK).map_err(|e| defect("open", e))?;
    template
        .apply_transaction(FIRST_SLIDE)
        .map_err(|e| defect("take a title slide", format!("{e}")))?;
    let engine = engine_over(template.document_bytes()).map_err(|e| defect("reopen", e))?;
    adopt_session(UNSAVED_PATH.to_string(), engine, None)
}

/// Publish `engine` as the process-wide session, invalidating everything
/// that described the previous one.
///
/// Split out of [`open_deck`] when `/api/new` arrived: both paths must bump
/// the render-cache generation before publishing and drop any verify job
/// after, and two copies of that sequence is one copy too many for a rule
/// whose whole purpose is that no request can observe a new deck through
/// old state.
fn adopt_session(path: String, engine: Engine, on_disk: Option<u64>) -> Result<u32, String> {
    let slide_count = engine.slide_count();

    // Bump the cache generation BEFORE publishing the new session, so no
    // request can observe a new deck while stale entries are still keyed
    // live.
    invalidate_renders();

    let mut guard = SESSION
        .lock()
        .map_err(|_| "viewer session lock was poisoned by an earlier panic".to_string())?;
    *guard = Some(Session::opened(path, engine, on_disk));
    // A new deck invalidates any report the previous one produced.
    if let Ok(mut jobs) = VERIFY.lock() {
        jobs.job = None;
    }
    Ok(slide_count)
}

/// Put `engine` in the place of the open deck, with the session lock
/// already held: for a change that must not let another request in between
/// reading the deck that is open and replacing it (going back to an
/// earlier version of its file, [`crate::version_routes`]).
///
/// The same discipline as [`adopt_session`]: the pictures of the deck that
/// was open are dropped before the new one can be seen, and its report
/// after. Holding the session lock across both is safe because nothing
/// holds the render cache or the verify job while waiting for the session.
pub(crate) fn replace_open_deck(
    slot: &mut Option<Session>,
    path: String,
    engine: Engine,
    on_disk: Option<u64>,
) -> u32 {
    let slide_count = engine.slide_count();
    invalidate_renders();
    *slot = Some(Session::opened(path, engine, on_disk));
    if let Ok(mut jobs) = VERIFY.lock() {
        jobs.job = None;
    }
    slide_count
}

/// Open `path` through the real engine, replacing any current session.
///
/// Returns the slide count, or a human-readable message. The message is
/// built from the engine's own `XnError` (its `E_*` code and text) rather
/// than invented here -- SPEC-09 section 8 wants the real code surfaced,
/// not a paraphrase.
pub(crate) fn open_deck(path: &str) -> Result<u32, String> {
    // A file this engine was never going to read gets a sentence about what
    // it is and what to do, rather than the engine's own (accurate, and
    // useless to most people) report that it is not a ZIP package.
    if let Some(why) = unsupported_reason(path) {
        return Err(why.to_string());
    }
    let expanded = PathBuf::from(path);
    let bytes = std::fs::read(&expanded).map_err(|e| format!("cannot read {path:?}: {e}"))?;

    // `Engine::open` borrows the blob bytes, and `Session` needs to outlive
    // this call, so the engine is built from a slice of the owned buffer
    // and the buffer's ownership moves into the engine's own retention.
    let engine = engine_over(&bytes)?;
    // Publishing is [`adopt_session`]'s, shared with `/api/new`: the
    // cache-generation bump and the stale-verify-job drop are required
    // identically by both, and a second copy here is a second place for
    // one of them to be forgotten.
    let slide_count = adopt_session(path.to_string(), engine, Some(fingerprint(&bytes)))?;
    remember(path, slide_count, true);
    Ok(slide_count)
}

/// Drop the current session, leaving the viewer with no document.
///
/// **Why the server closes rather than the page just covering itself.**
/// The start screen is shown exactly when no deck is open, and the page
/// learns that from `/api/deck`. A page that returned to the start screen
/// while the server still held a session would be showing a state the
/// server disagrees with: a reload would snap back to the deck, and
/// `/api/slide` would still serve its pixels. Closing for real keeps the
/// one answer in one place.
///
/// Discards unsaved edits, which is why the page confirms first -- there is
/// no persistence here beyond an explicit save, by design (SPEC-09: the
/// viewer never writes over the file it opened).
///
/// # Errors
/// Only if the session lock was poisoned by an earlier panic.
pub(crate) fn close_session() -> Result<(), String> {
    // Same ordering as adopting one: no request may observe the absence of
    // a deck while renders of the old one are still keyed live.
    invalidate_renders();

    let mut guard = SESSION
        .lock()
        .map_err(|_| "viewer session lock was poisoned by an earlier panic".to_string())?;
    *guard = None;
    if let Ok(mut jobs) = VERIFY.lock() {
        jobs.job = None;
    }
    Ok(())
}

/// Put `path` at the front of the recent list ([`recent`]).
///
/// `wants_picture` asks [`serve_slide`](crate::render::serve_slide) to keep its next small render of
/// the first slide as this entry's picture -- right for a file just opened,
/// whose renders ARE that file. A file just written by a save passes
/// `false` and offers the render it already has instead (see
/// [`serve_save_to`](crate::save::serve_save_to)).
///
/// Does nothing, quietly, when this machine has nowhere to keep a list.
pub(crate) fn remember(path: &str, slide_count: u32, wants_picture: bool) -> Option<String> {
    let dir = recent::data_dir()?;
    let key = recent::record(
        &dir,
        &recent::normalise(path),
        slide_count,
        recent::now_unix(),
    )?;
    if wants_picture {
        if let Ok(mut wanted) = THUMB_WANTED.lock() {
            *wanted = Some(key.clone());
        }
    }
    Some(key)
}

/// Why a file with this name is not one this engine opens, in words a
/// person can act on -- or `None` for a name it will try.
///
/// Decided on the extension alone, before anything is read: these are the
/// presentation formats people reasonably expect a slide program to open
/// and that are not PresentationML packages. `.gslides` deserves its own
/// sentence because it is not a presentation at all -- Google Drive's
/// desktop app leaves it as a pointer to a document that lives online.
pub(crate) fn unsupported_reason(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, ext)| ext)?;
    Some(match ext {
        "gslides" => {
            "This is a shortcut to a Google Slides presentation that is stored online, \
             not the presentation itself. Open it in Google Slides, copy its link, and \
             paste the link into From Google Slides on Xenon's home page."
        }
        "ppt" | "pps" | "pot" => {
            "This is the older PowerPoint format from before 2007. Open it in PowerPoint \
             or Google Slides, save it as a .pptx, and open that instead."
        }
        "odp" => {
            "This is an OpenDocument presentation. Save it as a PowerPoint (.pptx) file \
             from the program that made it, and open that instead."
        }
        "key" => {
            "This is a Keynote presentation. In Keynote, choose File, then Export To, \
             then PowerPoint, and open the file it writes."
        }
        _ => return None,
    })
}

/// `{"open":bool,"path":str,"slide_count":n,"slide_cx_emu":n,"slide_cy_emu":n,"edited":bool}`
/// -- the page's whole idea of document state. `edited` is
/// [`Session::edited`]: whether the open deck holds edits that came from
/// this session, which a page loaded after them has no other way to know. Deliberately tiny: SPEC-09's
/// "the viewer holds no document state outside the worker" means the page
/// should be able to rebuild its entire view from this plus per-slide image
/// requests.
///
/// **Every number is read from the engine on every call** -- see
/// [`Session`]'s doc comment for the stale-cache bug that rule replaced. The
/// slide size is here for the strip's virtualization arithmetic: a
/// virtualized list has to know its row height before any thumbnail
/// arrives, and guessing 16:9 would make a 4:3 deck's strip jump. It is the
/// engine's own [`Engine::slide_size_emu`], not a viewer guess.
pub(crate) fn deck_state_json() -> String {
    match SESSION.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(session) => {
                let (cx, cy) = session.engine.slide_size_emu();
                let theme = session
                    .engine
                    .deck_theme()
                    .map_or_else(|| "null".to_string(), |t| format!(r#""{}""#, t.id));
                format!(
                    r#"{{"open":true,"path":"{}","slide_count":{},"slide_cx_emu":{},"slide_cy_emu":{},"edited":{},"saved":{},"theme":{theme},"original_look":{},"can_undo":{},"can_redo":{},"title":"{}"}}"#,
                    http::json_escape(&session.path),
                    session.engine.slide_count(),
                    cx,
                    cy,
                    session.edited,
                    session.saved,
                    session.engine.can_restore_look(),
                    session.engine.can_undo(),
                    session.engine.can_redo(),
                    http::json_escape(&deck_title(session)),
                )
            }
            None => r#"{"open":false,"path":"","slide_count":0}"#.to_string(),
        },
        Err(_) => r#"{"open":false,"path":"","slide_count":0,"error":"session lock poisoned"}"#
            .to_string(),
    }
}
