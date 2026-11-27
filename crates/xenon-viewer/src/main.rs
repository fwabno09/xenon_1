//! `xenon-viewer` -- SPEC-09's review surface: open a `.pptx`, look at the
//! slides the engine renders, step through them, and read the engine's own
//! verify report.
//!
//! # How this relates to SPEC-09 as written
//!
//! SPEC-09 describes the viewer as "a browser app over the WASM engine".
//! **This binary is not that**, and the difference is deliberate and worth
//! stating up front rather than discovering later:
//!
//! - The WASM route needs a JS marshalling layer, which needs
//!   `wasm-bindgen`. That crate is written up in
//!   `docs/decisions/dep-intake-011-wasm-bindgen.md` as **PROPOSED, NOT
//!   ADOPTED** -- an open dependency-intake decision belonging to the repo
//!   owner, not to this crate. `crates/xenon-wasm` accordingly still has
//!   zero third-party dependencies and no JS bindings.
//! - So this crate takes the other route to the *same* invariants: a
//!   loopback-only HTTP server that calls the real
//!   [`xenon_core::engine::Engine`] in-process and serves its bytes to a
//!   browser page. When/if `wasm-bindgen` is adopted, the page this crate
//!   serves is straightforwardly re-pointable at a WASM worker, because it
//!   only ever talks to the four endpoints below -- none of which expose
//!   anything the WASM facade could not also provide.
//!
//! **The three SPEC-09 invariants this binary really does hold:**
//!
//! - **VV-INV-1 (engine pixels only).** Every pixel the page displays is
//!   the byte output of [`Engine::render_png`]. This crate contains no
//!   layout, no rasterization, and no second rendering path -- it cannot
//!   draw a slide even in principle. The page `<img>`-tags engine PNG bytes
//!   and nothing else.
//! - **VV-INV-2 (local-only).** The listener binds `127.0.0.1` explicitly
//!   (never `0.0.0.0`), so it is unreachable from off-machine. The served
//!   page loads no external resource: no CDN, no font, no analytics, no
//!   `fetch` to any origin but its own. Deck bytes never leave the process
//!   that opened them. The page has exactly one way to send the *browser*
//!   somewhere else, and only when asked: opening from a Google Slides
//!   link opens that presentation's download address in a new tab (see
//!   "The home page and the recent list"). Nothing is loaded into this page
//!   from there, and nothing of an open deck goes with it.
//! - **VV-INV-3 (report verbatim).** `/api/verify` returns
//!   [`Engine::verify`]'s canonical JSON **byte-for-byte**, with no
//!   re-scoring, filtering, or hiding. The page's severity filter is a
//!   display-time affordance over a report it received whole.
//!
//! # Dense reports and long-running verifies (VV-REQ-7 / VV-REQ-10)
//!
//! A real 28-slide deck produces 2063 diagnostics from a `verify` call that
//! takes ~33 s. Two consequences are handled here rather than left to the
//! user to interpret:
//!
//! - **`verify` runs on a worker thread and is polled** (`/api/verify/start`,
//!   `/api/verify/status`, `/api/verify/result`, `/api/verify/cancel`), so
//!   the page can show elapsed time, prove the server is still answering,
//!   and offer a cancel. **VV-INV-3 survives the move**: the result endpoint
//!   returns the `String` [`Engine::verify`] returned, byte-for-byte, and
//!   `served_job_result_is_byte_identical_to_engine_verify` proves it over a
//!   real socket. The transport is still a single fixed-length body -- 969 KB
//!   over loopback is not the 33 s, the engine is, so chunking the response
//!   would buy nothing and would only add a place for the bytes to drift.
//! - **The accept loop is therefore thread-per-connection**, because a
//!   progress poll is worthless if the 33 s call is holding the only thread.
//!
//! The engine exposes no intermediate progress for `verify` (its only
//! in-flight hook is [`xenon_core::cancel::CancelHandle`]), so what the page
//! shows is elapsed time plus server liveness, *labelled as such* -- not a
//! fabricated percentage.
//!
//! # Browsing, editing and presenting (this run's three additions)
//!
//! - **`/api/browse`** lists directories and PresentationML files so a deck
//!   can be opened without knowing its path. It lists *names*; it opens
//!   nothing and reads no file contents. Its reach is the reach the person
//!   at this machine already has through any file dialog, and it is
//!   defensible only because [`serve`] binds loopback -- if that ever
//!   changes, this endpoint is the first thing that must not survive.
//! - **`/api/model` and `/api/edit`** are thin passthroughs to
//!   [`Engine::model_view`] and [`Engine::apply_transaction`], with the same
//!   verbatim-bytes posture `/api/verify` already had: this crate parses
//!   neither the query nor the transaction, and forwards the engine's own
//!   answer -- including its own `error-0.1` refusals -- unaltered. The
//!   editing surface is therefore *exactly* the engine's own op set
//!   (twenty-three ops — see `xenon_core::transaction::OP_SET_VERSION` for
//!   the list and for the growth rule they were added under) and cannot
//!   drift wider, because nothing here knows how to compose another.
//!   `the_edit_panel_composes_exactly_the_engines_current_op_set` pins
//!   that at the page level, and is what fails if the engine's set and
//!   this page's ever diverge — DM-REQ-17 requires them to grow
//!   together.
//! - **`/api/save`, `/api/save/bytes`, `/api/save/to`** serialize once,
//!   stage the result, and then either hand it to the browser as a download
//!   or write it to a path. `save/to` never overwrites unasked -- an
//!   existing destination is a 409 with the path named, and only
//!   `?replace=1`, which the page sends after asking, writes over it (the
//!   old file kept in the backups folder). `/api/save/here` (Ctrl+S and
//!   saving automatically) writes over the deck's own file, backed up the
//!   first time.
//!
//! The one correctness rule tying the editing surface to the rest of this
//! file: **a successful transaction invalidates every cached render**
//! ([`invalidate_renders`]), because the cache holds pictures of a document
//! that no longer exists. A *refused* transaction must not, since
//! DM-REQ-18's rollback leaves those renders correct.
//! `an_applied_transaction_invalidates_every_cached_render` and
//! `a_refused_transaction_leaves_the_render_cache_alone` hold both halves.
//!
//! Presentation mode is entirely in the page: the same engine PNGs on
//! black, at the display's size. It adds no rendering path, which is why it
//! needs nothing here.
//!
//! # The home page and the recent list
//!
//! With no deck open the page is a home page: open a presentation, create
//! one, or pick up one opened before. That last part is the only state this
//! binary keeps between runs, and [`recent`] holds all of it -- a short
//! list of file paths and, for each, the engine's own small render of the
//! first slide, in the user's per-application data folder.
//!
//! - **VV-INV-1 holds for the pictures.** Each is the byte output of one
//!   earlier [`Engine::render_png`] call, stored and served back unmodified
//!   (`an_opened_presentation_is_remembered_with_the_engines_own_picture`
//!   compares the bytes). A render made after an unsaved edit is never
//!   kept: it would be a picture of a document that exists nowhere on disk.
//! - **VV-INV-2 holds for the list.** It records where files are, not what
//!   is in them, and nothing reads it but this loopback listener.
//! - **Google Slides** presentations are documents on Google's servers,
//!   not files, so one is opened from its link. The page builds the
//!   presentation's own download address (`/export/pptx` on
//!   `docs.google.com`, from the id in the pasted link -- no other host or
//!   path is ever accepted) and hands it to the browser in a new tab, where
//!   the person's own Google sign-in applies. It then watches the Downloads
//!   folder through `/api/browse` and opens the copy when it lands. This
//!   process makes no connection of its own, before or after
//!   (`the_google_slides_link_is_the_pages_only_way_off_this_machine`).
//!   A `.gslides` shortcut or an old `.ppt` is answered with what it is and
//!   what to do ([`unsupported_reason`]) rather than with "not a ZIP
//!   package".
//!
//! # Editing on the slide: the format bar and the typing field
//!
//! The everyday way to edit is on the slide itself, with one bar above it.
//! **There is no panel on the right.** What used to be its three tabs are
//! three buttons on the bar -- Slide, Shape, Text -- and each opens the
//! sections that tab held as a dropdown fixed over the page, so opening
//! one takes no room from the slide and a press anywhere else shuts it.
//! (For one commit the panel held the slide's options only and the other
//! two tabs were parked; that left a list of things nobody could reach.
//! All of it is reachable again.)
//!
//! **While text is being typed, the bar is the text's alone.** The insert,
//! slide, shape and arrange controls step aside for as long as a typing
//! session is open, and the text group holds everything that can be done
//! to text: font, size, bold, italic, underline, strikethrough, colour,
//! highlight, alignment, lists and their levels, line, paragraph and
//! letter spacing, super- and subscript, capitals, where the text sits in
//! its box, fitting, wrapping, columns, direction, and links. There is no
//! second toolbar at the text. With a shape merely selected the group
//! shows its few most used controls beside the shape's own. A setting
//! this preview cannot draw says so in its menu and again in the status
//! line when it is chosen.
//!
//! - **The bar is not a second editor.** It shows the controls for what is
//!   selected (the slide, a shape, a shape with text) and each one posts
//!   ops the engine already has, through the same `/api/edit` the panel
//!   uses. Selecting, moving and resizing a shape on the slide end in one
//!   `set_shape_transform`.
//! - **Typing on the slide is an input, not a renderer** (VV-INV-1). The
//!   field is an editable box laid over the shape. What it holds reaches
//!   the document only as ops -- `set_run_text` for the run a change falls
//!   in, `insert_paragraph`/`delete_paragraph` for lines -- computed against
//!   the engine's own text model, re-read before every commit, and posted
//!   as one transaction when the typing pauses. The slide seen after
//!   clicking away is the engine's render and nothing else.
//! - **The field is dressed as the engine reports the text**, so what is
//!   typed keeps its look while it is typed: size, weight, slant,
//!   underline, strikethrough, colour, font, alignment and bullets, each
//!   read from the text view (which reports a paragraph's bullet and a
//!   run's typeface for this purpose). It is built from that report with
//!   text nodes and inline styles; the only thing read back from it is
//!   its text; a paste is plain text; the browser's own formatting
//!   commands are refused. It is an approximation in the browser's fonts
//!   of a picture the engine will draw exactly -- and it is replaced by
//!   that picture the moment the typing ends. So that nothing jumps at
//!   that moment, the field follows the engine's picture rather than the
//!   file where the two differ: a typeface is shown in the face the
//!   engine's preview draws it in (`previewFace`: four families, every
//!   other typeface in the first -- choosing one of those says so in the
//!   status line), and a bullet or number sits where the engine puts it.
//!   The box itself is the colour the slide shows behind the text
//!   (`colourBehind`: the shape's fill, else the shape under it, else the
//!   slide's background from the slide view) -- never a colour chosen
//!   from the text's own, which once turned the box black under yellow
//!   text.
//!   (It was a plain `textarea`
//!   first. That could show no formatting, so each pause redrew the slide
//!   underneath it to let the formatting be glimpsed: coloured or
//!   bulleted text went plain while it was typed, and every pause
//!   stalled. Both were reported, and both went with the `textarea`.)
//! - **Nothing is drawn while typing.** A commit of typing, and a change
//!   of formatting made from the bar while typing, go to the engine
//!   without the slide being rendered again; the field shows the result.
//!   The slide and its thumbnail are drawn once, when the typing ends,
//!   and the field stays up until that picture is ready. The two kinds
//!   of change take turns on one queue, because both read the text model
//!   and then write ops worked out from it.
//! - **Formatting reaches exactly the selected characters.** A run the
//!   selection only partly covers is split first (`split_run`, op set
//!   0.21: two runs with identical formatting), and the splits and the
//!   style ops go in ONE transaction.
//! - **With only a caret, character formatting is for what is typed
//!   next** -- not for all the text in the box, which is what it used to
//!   do and what was reported. The change waits in a *pending piece*: an
//!   empty piece of the field at the caret, dressed the way the next
//!   letters will look. Letters typed there land in it; when the typing
//!   is sent, the piece's characters get its formatting by the same
//!   split-and-style transaction a selection gets. A pending piece nobody
//!   types in is dropped when the caret leaves, and the document never
//!   hears of it. (With a shape selected and no typing going on, the bar
//!   still formats all of that shape's text.)
//! - **Highlight is drawn, and can be taken off.** The engine paints a
//!   run's `a:highlight` as a box behind its glyphs and reports it in the
//!   text view; the field shows it from that report. The highlighter's
//!   palette has a "No highlight" row, which sends `set_run_highlight`
//!   with `color_rgb: null` (op set 0.22). Alignment is one button that opens
//!   left, centre, right and justify. Alignment is a paragraph's
//!   property: with a selection it goes to the paragraphs the selection
//!   touches, with only a caret to the caret's paragraph, and with the
//!   shape selected but not being typed in to all of them.
//! - **An edit redraws in place.** The slide's picture and its thumbnail
//!   are replaced inside the elements that already show them: the new
//!   picture is fetched and decoded while the old one stays up, then
//!   takes its place in one step. Only the slides whose parts the edit
//!   changed (the engine's `dirty_parts`) are drawn again; every picture
//!   is dropped only when slides are added, removed or reordered or the
//!   page size changes, when a picture could otherwise be left on the
//!   wrong slide. The fade-up belongs to turning to another slide and to
//!   a thumbnail arriving where there was none -- never to an edit, where
//!   it was a blink of the whole window.
//! - **Pictures are objects like any other.** The shape view answers
//!   for a `p:pic` and `set_shape_transform` accepts one, so a picture
//!   gets a selection box and is moved, resized (in proportion, from its
//!   corner), turned, copied, reordered and deleted like a shape. It is
//!   not offered a fill or an outline.
//! - **Tables, charts and groups move as one.** A table or chart in an
//!   opened deck (a graphic frame) gets a box and is moved like a picture;
//!   a table's frame has no resize corner, because a table's size comes
//!   from its columns and rows. A group is one box too, and what is inside
//!   it is reached by double-clicking the piece (or clicking the selected
//!   group again). A table, chart or diagram made from the Insert menu is
//!   built as one group, so it moves as one thing. Copying a group is not
//!   available yet (the engine's `duplicate_shape` does not take one).
//! - **Spelling and grammar are checked on this machine** (`spell`,
//!   `grammar`, `proof`): a bundled US English word list and a set of
//!   rules; no text is sent anywhere. Red is spelling, blue is grammar; a
//!   click on the words offers the fix, which is made with the same text
//!   ops typing uses, so formatting is kept. The lines are chrome over the
//!   editor -- boxes where `Engine::slide_text_layout` says the words were
//!   drawn, and highlight ranges in the typing field -- so no render, no
//!   thumbnail, no saved file and no slide show can contain one. Text in
//!   table frames, SmartArt and charts is not checked; nor is a slide that
//!   is mostly another language; British spellings are marked.
//! - **Themes** are the engine's twelve (`set_theme`): the picker's cards
//!   are the engine's own renders of a small sample in each, so a card
//!   cannot show a theme other than the one it applies. "Original look"
//!   takes them off with later edits kept, until the file is closed.
//! - **Known limits:** a new line copies size, weight, colour, font,
//!   alignment and bullet from the line above, but not its list level,
//!   spacing or highlight, which the text model does not report; a line
//!   break inside a paragraph cannot be typed (Shift+Enter starts a new
//!   paragraph); this branch's renderer draws a bullet one em to the left
//!   of the text whatever the paragraph's indent, and the field does the
//!   same so that nothing moves when the typing ends; and there is no
//!   undo beyond the browser's own for what was just typed, so deleting a
//!   shape asks twice.
//! - **One palette** serves every colour control in the page: a grid of
//!   common colours, the browser's own chooser, and the exact six-digit
//!   value the panel has always taken.
//! - **Insert** offers shapes (an `add_shape` plus an outline the renderer
//!   really draws -- the gallery is checked against the engine's own
//!   list), lines (`add_shape`'s `line` kind, op set 0.20), and three
//!   things built *from* shapes: a table, a chart and a diagram. Those are
//!   rectangles, lines and text boxes laid out by the page, each one
//!   editable like any other shape. They are **not** `a:tbl`, chart parts
//!   or SmartArt, which this engine cannot write yet, and the page says so
//!   where it offers them rather than letting the names imply it.
//! - **Copy, cut and paste** hold ids, never content, and never touch the
//!   system clipboard. A paste on the same slide is `duplicate_shape`; on
//!   another slide it is `duplicate_shape` with a `slide` (op set 0.20),
//!   which the engine refuses for shapes that lean on their own slide's
//!   relationships; a slide is `duplicate_slide` and `reorder_slide`. A
//!   cut is carried out when it is pasted, in one transaction -- until
//!   then nothing has left the document.
//!
//! # What this slice does NOT do, stated plainly
//!
//! SPEC-09's full v0.2 surface is still wider than this. Not implemented
//! here, and not pretended otherwise anywhere in the UI:
//!
//! - **Diagnostic geometry overlays** (VV-REQ-12's EMU->px parity work).
//!   The page *does* now draw a selection outline, positioned from the
//!   engine's own reported `xfrm` as a percentage of the deck's `p:sldSz`
//!   -- but that is chrome for the editing surface, not the diagnostic
//!   overlay VV-REQ-12 specifies, and no diagnostic's geometry is drawn.
//!   VV-REQ-7's "per-slide cap of overlay simultaneously drawn = 200"
//!   accordingly still has nothing to cap.
//! - **Before/after deck comparison** (flow V2.5) and **reference-render
//!   comparison** (flow V4).
//! - **Report export to file.** The page holds the report verbatim and
//!   never turns it into one.
//! - **Every mutation outside the engine's twenty-three ops**: no slide
//!   delete, reorder or duplicate, and no gradient or picture fill. Those
//!   are absent because no write primitive exists for them, not because
//!   the page declines to offer them.
//! - **Nothing about text creation, any more.** Every text-creating op
//!   used to produce a run with no `a:rPr`, which `set_run_style` and
//!   `set_run_hyperlink` both require — so text added here could be
//!   rewritten but not formatted or linked. The creating emitters now
//!   write an empty `a:rPr`, and every run is styleable regardless of
//!   origin.
//! - **The full normative keyboard map** (the implemented subset is listed
//!   in the page's own footer).
//!
//! VV-REQ-10's `<=` 500 ms round-trip target is `\pending` in the spec
//! itself; the page measures and displays the real number rather than
//! claiming the budget. What is here is SPEC-09 section 2.1 "open &
//! inspect", the read-only half of section 2.2 "verify & triage", and the
//! narrow slice of section 2.3 the engine's frozen op set actually
//! supports -- and the page says so in its own footer rather than implying
//! completeness.

mod grammar;
mod http;
mod proof;
mod recent;
mod spell;

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use xenon_core::cancel::CancelHandle;
use xenon_core::engine::{Blob, Engine};

/// The page, compiled in. Serving it from disk would make the binary
/// depend on its own source layout at runtime; `include_str!` keeps
/// `xenon-viewer` a single self-contained artifact, which is also what
/// VV-INV-2's "loads no external resource" posture wants.
const UI_HTML: &str = include_str!("ui.html");

/// The tab icon: the same violet tile and two-chevron mark the home page,
/// the editor's bar and the About sheet show.
///
/// Served from this loopback listener rather than inlined into the page
/// as a `data:` URI, because an SVG has to name its own XML namespace
/// and that namespace is spelled as a URL. It is an identifier, never
/// fetched -- but keeping it out of the page means the page's own
/// "names no off-machine origin" check stays a plain substring test
/// with no exception to explain.
const FAVICON_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">"##,
    r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">"##,
    r##"<stop offset="0" stop-color="#7c3aed"/><stop offset="1" stop-color="#c084fc"/>"##,
    r##"</linearGradient></defs>"##,
    r##"<rect width="64" height="64" rx="15" fill="url(#g)"/>"##,
    r##"<path d="M17 18 L29 32 L17 46 M47 18 L35 32 L47 46" stroke="#fff" "##,
    r##"stroke-width="7" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"##,
    r##"</svg>"##
);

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
const BLANK_DECK: &[u8] = include_bytes!("../assets/blank.pptx");

/// What [`deck_state_json`] reports as the `path` of a deck that has never
/// been saved anywhere. Deliberately not a filename: there is no file, and
/// showing a plausible-looking one would invite a user to go looking for
/// it. The page shows this verbatim and the save sheet starts from a blank
/// destination when it is in force.
const UNSAVED_PATH: &str = "(new presentation)";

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
struct Session {
    path: String,
    engine: Engine,
    /// Whether transactions have been applied to this deck since it was
    /// opened (and not since undone wholesale by `reset_all`).
    ///
    /// This is not a copy of something the engine can answer -- the engine
    /// has no "is this document different from the file it came from" --
    /// and it is here because the PAGE cannot be trusted with it: the page
    /// can be closed and reopened while this process and its edits live
    /// on, and a fresh page that believed "nothing has changed" let those
    /// edits be discarded without a word.
    edited: bool,
    /// Whether the bytes staged for saving are this document as it is now.
    staged: bool,
    /// Whether the document as it is now has been written to a file: what
    /// decides if leaving it has to ask.
    saved: bool,
    /// What this session last read from or wrote to `path` ([`fingerprint`]),
    /// or `None` for a deck with no file. Saving over the file
    /// ([`serve_save_here`]) checks the file still holds this, so a change
    /// made to it by another program is asked about, not silently replaced.
    on_disk: Option<u64>,
    /// Whether the file at `path` was copied to the backups folder before
    /// this session first wrote over it ([`backup_before_overwrite`]).
    backed_up: bool,
    /// The name given to a presentation that has no file yet, which its
    /// first save is named after. A deck with a file is named by its file.
    title: Option<String>,
}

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

/// `raw` as a file name for a presentation, without its extension -- or,
/// in words a person can act on, why it cannot be one.
fn title_to_leaf(raw: &str) -> Result<String, String> {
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
    if let Some(c) = title.chars().find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control()) {
        let shown = if c.is_control() { "control characters".to_string() } else { c.to_string() };
        return Err(format!("A file name cannot contain {shown}"));
    }
    let upper = title.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err(format!("{title} is a name Windows keeps for itself; choose another"));
    }
    Ok(title)
}

/// `POST /api/rename` with the new title as the body: renames the
/// presentation, as Google Slides does from the name at the top. A deck
/// with a file has the file renamed where it is (keeping its extension),
/// and saves go to the new name from then on; a file of that name already
/// there is never replaced. A deck with no file keeps the name for its
/// first save. Replies `{"title":..,"path":..}`.
fn serve_rename(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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
            return http::respond(stream, 500, "application/json", br#"{"error":"session lock poisoned"}"#)
        }
    };
    let Some(session) = guard.as_mut() else {
        return http::respond(stream, 400, "application/json", br#"{"error":"no deck open"}"#);
    };
    let reply = |title: &str, path: &str| {
        format!(r#"{{"title":"{}","path":"{}"}}"#, http::json_escape(title), http::json_escape(path))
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
    let (old_s, new_s) = (old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());
    if new_s == old_s {
        let body = reply(&title, &old_s);
        return http::respond(stream, 200, "application/json", body.as_bytes());
    }
    // Only the case of a letter changing is the same file on Windows.
    let same_file = cfg!(windows) && new_s.eq_ignore_ascii_case(&old_s);
    if new.exists() && !same_file {
        let why = format!(
            "There is already a file called {} in that folder; choose another name",
            new.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        );
        let body = format!(r#"{{"error":"{}","exists":true}}"#, http::json_escape(&why));
        return http::respond(stream, 409, "application/json", body.as_bytes());
    }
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
    drop(guard);
    // The recent list follows the file to its new name.
    if let Some(dir) = recent::data_dir() {
        recent::remove(&dir, &recent::key_of(&recent::normalise(&old_s)));
        recent::remove(&dir, &recent::key_of(&old_s));
    }
    remember(&new_s, slides, true);
    let body = reply(&title, &new_s);
    http::respond(stream, 200, "application/json", body.as_bytes())
}

/// How many backups the backups folder keeps: the newest, by name (each
/// name starts with the time it was taken).
const MAX_BACKUPS: usize = 30;

/// Keep a copy of the file at `path` in the data folder's `backups`
/// before it is written over -- once per session per file, so saving
/// automatically, every few seconds, can never cost the version that was
/// there when the person started. Nothing to keep (no file there, or no
/// data folder) is not a failure.
///
/// # Errors
/// When there is a file and a data folder and the copy could not be made:
/// the caller then does not overwrite.
fn backup_before_overwrite(path: &std::path::Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let Some(dir) = recent::data_dir().map(|d| d.join("backups")) else {
        return Ok(None);
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let name = path.file_name().map_or_else(|| "presentation.pptx".into(), |n| n.to_string_lossy().into_owned());
    let dest = dir.join(format!("{} {name}", recent::now_unix()));
    std::fs::copy(path, &dest).map_err(|e| format!("cannot keep a backup of {name}: {e}"))?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut names: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        names.sort();
        let extra = names.len().saturating_sub(MAX_BACKUPS);
        for old in names.into_iter().take(extra) {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(Some(dest))
}

/// Write `bytes` over `path`: to a temporary file beside it first, then
/// renamed over, so a failure part-way leaves the file as it was. The
/// error is in words a person can act on.
fn write_over(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let name = path.file_name().map_or_else(|| "presentation".into(), |n| n.to_string_lossy().into_owned());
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
fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Process-wide open deck, if any. `Engine`'s render/verify methods take
/// `&mut self`, so this `Mutex` is what serializes them now that the accept
/// loop is thread-per-connection (see [`serve_on`]).
///
/// **Lock order, one rule:** [`SESSION`] may be acquired *before* [`VERIFY`]
/// (the verify worker does exactly that, to publish its cancel handle while
/// it owns the engine). [`VERIFY`] is never held while acquiring
/// [`SESSION`]. Every request handler takes at most one of the two, so the
/// worker is the only place both are ever held and there is no cycle.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// Rendered PNG bytes, keyed by `(slide, scale-bits)`, behind their OWN
/// lock.
///
/// **Why a separate lock rather than a field on [`Session`].** A render
/// holds `SESSION` for its whole duration (`Engine::render_png` takes
/// `&mut self`). If the cache lived inside that lock, a cache HIT --
/// microseconds of work -- would still queue behind whatever render was
/// running. Split, an already-rendered slide is served immediately no
/// matter what else is in flight, which is what makes stepping back and
/// forth through a deck feel instant after the first pass. Measured on a
/// real 28-slide deck: cold 0.236s, cached 0.0068s, and 0.014s for a
/// cached slide requested while six renders were in flight.
///
/// **Generation-tagged, and that is the correctness part.** [`open_deck`]
/// bumps `generation` and drops the map *before* publishing the new
/// session, and a render that finishes after a deck change refuses to
/// store -- so a previous deck's slide can never be served for the current
/// one, the bug a naive `(slide, scale)` key would have had.
static RENDER_CACHE: Mutex<Option<RenderCache>> = Mutex::new(None);

/// The recent-list entry still waiting for a picture of its first slide,
/// by [`recent::key_of`] -- set when a file is opened, taken by the first
/// small render of slide 1 ([`serve_slide`]), and dropped by anything that
/// makes the document stop being the file that was opened: an edit, a
/// close, another deck ([`invalidate_renders`] runs for all three).
///
/// That last rule is what keeps the start page honest. The picture beside a
/// file's name must be a picture of THAT FILE, and a render taken after an
/// unsaved edit would be a picture of something that exists nowhere on
/// disk.
static THUMB_WANTED: Mutex<Option<String>> = Mutex::new(None);

/// The largest render scale kept as a recent-list picture. The slide strip
/// asks for 0.28; the stage's full-size render is deliberately not kept.
const THUMB_MAX_SCALE: f64 = 0.5;

/// 256 MiB of PNG bytes -- generous for a deck at viewing scales, small
/// enough that a pathological 500-slide deck cannot exhaust a workstation.
const MAX_CACHE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Default)]
struct RenderCache {
    generation: u64,
    bytes_held: usize,
    entries: BTreeMap<(u32, u64), Vec<u8>>,
}

/// What a finished verify job produced.
///
/// The first two variants hold **engine bytes verbatim** and are the only
/// ones `/api/verify/result` ever forwards as a payload:
/// [`VerifyOutcome::EngineReport`] is the exact `String` [`Engine::verify`]
/// returned and [`VerifyOutcome::EngineError`] is the exact `error-0.1`
/// record [`xenon_core::error::XnError::record`] produced. Neither is
/// re-parsed, re-serialized, trimmed, or summarized anywhere in this file --
/// that is VV-INV-3 ("report verbatim") continuing to hold after the call
/// moved off the request thread.
///
/// [`VerifyOutcome::ViewerError`] is deliberately a *third* variant rather
/// than a synthesized `error-0.1` record: the conditions it covers (no deck
/// open, a poisoned lock, a cancel that landed before the engine call
/// started) are the viewer's own, and inventing engine-shaped JSON for them
/// would be exactly the kind of quiet fabrication VV-INV-3 exists to
/// prevent. It ships as the same `{"error":...}` envelope this crate
/// already uses for its own failures.
enum VerifyOutcome {
    EngineReport(String),
    EngineError(String),
    ViewerError(String),
}

/// One `Engine::verify` call, in flight or finished.
struct VerifyJob {
    id: u64,
    started: Instant,
    /// A clone of the running engine's own [`CancelHandle`], published by
    /// the worker once it owns the engine. It has to live *here* rather than
    /// be fetched from [`SESSION`] on demand, because the whole point is to
    /// reach a call that is currently holding the session lock.
    cancel: Option<CancelHandle>,
    cancel_requested: bool,
    /// `None` while the engine call is still running.
    outcome: Option<VerifyOutcome>,
    /// Wall-clock duration, frozen when the job finished.
    elapsed_ms: u64,
}

/// At most one verify job at a time: a second concurrent `Engine::verify`
/// would just queue on [`SESSION`] anyway, and one job means the page never
/// has to reason about which report it is looking at.
struct VerifyJobs {
    next_id: u64,
    job: Option<VerifyJob>,
}

/// See [`SESSION`] for the lock-order rule this participates in.
static VERIFY: Mutex<VerifyJobs> = Mutex::new(VerifyJobs {
    next_id: 1,
    job: None,
});

/// Live connection threads, so the accept loop can refuse rather than spawn
/// without bound. Loopback-only means the realistic peer is one browser
/// (six-ish connections), so this cap is a backstop against a runaway local
/// client, not a load-shedding policy.
static LIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);
const MAX_LIVE_CONNECTIONS: usize = 64;

/// `Duration` -> whole milliseconds, saturating. `as_millis` is `u128`;
/// this crate's lints deny `unwrap`, and a viewer that panicked on a
/// 584-million-year verify would be a strange thing to ship.
fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port: u16 = 7391;
    let mut deck: Option<String> = None;
    let mut open_browser = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                let Some(raw) = args.get(i + 1) else {
                    eprintln!("xenon-viewer: --port needs a value");
                    return ExitCode::from(3);
                };
                match raw.parse::<u16>() {
                    Ok(p) if p > 0 => port = p,
                    _ => {
                        eprintln!("xenon-viewer: --port {raw:?} is not a valid port");
                        return ExitCode::from(3);
                    }
                }
                i += 2;
            }
            "--open" | "-o" => {
                open_browser = true;
                i += 1;
            }
            "--data-dir" => {
                let Some(raw) = args.get(i + 1).filter(|v| !v.trim().is_empty()) else {
                    eprintln!("xenon-viewer: --data-dir needs a folder");
                    return ExitCode::from(3);
                };
                recent::set_dir(Some(PathBuf::from(raw)));
                i += 2;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                eprintln!("xenon-viewer: unrecognized flag {other:?}\n{USAGE}");
                return ExitCode::from(3);
            }
            other => {
                deck = Some(other.to_string());
                i += 1;
            }
        }
    }

    // Opening the deck named on the command line is a convenience, not a
    // precondition: the page has its own path box, so a failure here is
    // reported and the server still starts.
    if let Some(path) = deck {
        match open_deck(&path) {
            Ok(count) => println!("xenon-viewer: opened {path} ({count} slide(s))"),
            Err(message) => eprintln!("xenon-viewer: {message}"),
        }
    }

    match serve(port, open_browser) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xenon-viewer: {e}");
            ExitCode::from(1)
        }
    }
}

const USAGE: &str = "\
usage: xenon-viewer [FILE.pptx] [--port N] [--open] [--data-dir DIR]

Opens a local, loopback-only review UI over the real Xenon engine.
Every slide image it shows is Engine::render_png output (VV-INV-1);
the listener binds 127.0.0.1 only and the page loads nothing off-machine
(VV-INV-2).

The page can browse this machine for a deck, step through slides, present
full screen, run the engine's verify, and apply the engine's twenty-three
mutation ops (text, style, bullets, links, transform, fill, outline,
shadow, z-order, grouping, paragraph and run insert/delete, shape
insert/duplicate/delete, titles, slide backgrounds, new slides, reset)
before saving -- over its own file (Ctrl+S, and automatically after each
change), backed up first, or as a copy.

With no FILE it starts on the home page: open a presentation, create a
new one, or pick up one opened before. That list of recent files (paths
and a small picture of each first slide) is kept in this user's own
application-data folder, unless --data-dir or XENON_DATA_DIR names another.

  FILE.pptx      deck to open at startup (optional; the page can browse)
  --port, -p N   port to bind on 127.0.0.1 (default 7391)
  --open, -o     open the page in the default browser once listening
  --data-dir DIR keep the recent-presentations list in DIR
  --help, -h     this message";

/// Bind loopback and serve until the process is killed.
///
/// **VV-INV-2 is enforced here, in one line**: [`Ipv4Addr::LOCALHOST`],
/// never `UNSPECIFIED`/`0.0.0.0`. A viewer that bound all interfaces would
/// expose a stranger's deck-rendering surface to the local network, which
/// is exactly the posture SPEC-09's security section forbids.
///
/// # Errors
/// Binding failure (port already in use is the common one).
fn serve(port: u16, open_browser: bool) -> std::io::Result<()> {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let listener = TcpListener::bind(addr)?;
    println!("xenon-viewer: http://127.0.0.1:{port}  (loopback only; ctrl-c to stop)");
    let _ = std::io::stdout().flush();
    if open_browser {
        launch_browser(port);
    }
    serve_on(&listener)
}

/// Ask the operating system to show this viewer's own page in the person's
/// default browser -- what `--open` does, so starting Xenon is one action
/// rather than "run this, then go and type an address".
///
/// Only ever this process's own loopback address: the URL is built here
/// from the port just bound, never from input. Failing to launch is
/// reported and otherwise ignored; the address is already printed above
/// and the server is up either way.
fn launch_browser(port: u16) {
    let url = format!("http://127.0.0.1:{port}/");
    let spawned = if cfg!(windows) {
        // `start` is a cmd builtin; its first quoted argument is a window
        // title, hence the empty one.
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&url).spawn()
    };
    if let Err(e) = spawned {
        eprintln!("xenon-viewer: could not open a browser ({e}); visit {url}");
    }
}

/// The accept loop, split out from [`serve`] so a test can bind port 0 and
/// drive the real HTTP surface over a real socket rather than calling the
/// handlers directly.
///
/// **Thread-per-connection**, and the reason is the point of this loop
/// rather than an aesthetic preference: `Engine::verify` on a real deck
/// takes tens of seconds, and a progress endpoint that cannot be answered
/// while that call is in flight is not progress reporting -- it is the same
/// silence with more code behind it. Each connection therefore gets its own
/// thread; the engine itself is still serialized by [`SESSION`], so slide
/// requests issued during a verify queue behind it rather than racing it.
/// That queuing is a latency characteristic of a single `&mut self` engine,
/// not a correctness one, and it is exactly why the page caps its own
/// thumbnail fan-out at four (VV-REQ-10).
///
/// Every response still sets `Connection: close`, so a thread handles one
/// request and exits.
///
/// # Errors
/// Propagates nothing today (per-connection failures are logged); the
/// signature stays fallible because `incoming()` is.
fn serve_on(listener: &TcpListener) -> std::io::Result<()> {
    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                if LIVE_CONNECTIONS.load(Ordering::SeqCst) >= MAX_LIVE_CONNECTIONS {
                    let _ = http::respond(
                        &mut stream,
                        503,
                        "text/plain; charset=utf-8",
                        b"xenon-viewer is at its connection cap",
                    );
                    continue;
                }
                LIVE_CONNECTIONS.fetch_add(1, Ordering::SeqCst);
                let spawned = std::thread::Builder::new()
                    .name("xenon-viewer-conn".to_string())
                    .spawn(move || {
                        if let Err(e) = handle(&mut stream) {
                            // A browser closing a tab mid-request is
                            // routine; log and carry on rather than taking
                            // the server down.
                            eprintln!("xenon-viewer: connection error: {e}");
                        }
                        LIVE_CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
                    });
                if let Err(e) = spawned {
                    LIVE_CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
                    eprintln!("xenon-viewer: cannot spawn a connection thread: {e}");
                }
            }
            Err(e) => eprintln!("xenon-viewer: accept error: {e}"),
        }
    }
    Ok(())
}

fn handle(stream: &mut TcpStream) -> std::io::Result<()> {
    let Some(request) = http::read_request(stream)? else {
        return Ok(());
    };

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => http::respond(stream, 200, "text/html; charset=utf-8", UI_HTML.as_bytes()),
        ("GET", "/api/about") => {
            // Read from the build itself, so the page can never show a
            // version other than the binary that is answering.
            let body = format!(
                r#"{{"name":"Xenon Viewer","version":"{}","license":"{}"}}"#,
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_LICENSE")
            );
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("GET", "/favicon.svg") => {
            http::respond(stream, 200, "image/svg+xml", FAVICON_SVG.as_bytes())
        }
        ("GET", "/api/deck") => {
            let body = deck_state_json();
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("POST", "/api/close") => {
            match close_session() {
                Ok(()) => {
                    let body = deck_state_json();
                    http::respond(stream, 200, "application/json", body.as_bytes())
                }
                Err(message) => {
                    let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&message));
                    http::respond(stream, 500, "application/json", body.as_bytes())
                }
            }
        }
        ("POST", "/api/new") => {
            match open_blank_deck() {
                Ok(_) => {
                    let body = deck_state_json();
                    http::respond(stream, 200, "application/json", body.as_bytes())
                }
                Err(message) => {
                    let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&message));
                    http::respond(stream, 500, "application/json", body.as_bytes())
                }
            }
        }
        ("POST", "/api/open") => {
            let path = String::from_utf8_lossy(&request.body).trim().to_string();
            match open_deck(&path) {
                Ok(_) => {
                    let body = deck_state_json();
                    http::respond(stream, 200, "application/json", body.as_bytes())
                }
                Err(message) => {
                    let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&message));
                    http::respond(stream, 400, "application/json", body.as_bytes())
                }
            }
        }
        ("GET", "/api/slide") => serve_slide(stream, &request),
        ("GET", "/api/verify") => serve_verify(stream),
        ("POST", "/api/verify/start") => serve_verify_start(stream),
        ("GET", "/api/verify/status") => {
            let body = verify_status_json();
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("GET", "/api/verify/result") => serve_verify_result(stream, &request),
        ("POST", "/api/verify/cancel") => serve_verify_cancel(stream),
        ("GET", "/api/browse") => serve_browse(stream, &request),
        ("GET", "/api/recent") => {
            let body = recent::list_json(recent::data_dir().as_deref());
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("GET", "/api/recent/thumb") => serve_recent_thumb(stream, &request),
        ("POST", "/api/recent/remove") => {
            let key = String::from_utf8_lossy(&request.body).trim().to_string();
            if let Some(dir) = recent::data_dir().filter(|_| recent::is_key(&key)) {
                recent::remove(&dir, &key);
            }
            let body = recent::list_json(recent::data_dir().as_deref());
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("POST", "/api/recent/clear") => {
            if let Some(dir) = recent::data_dir() {
                recent::clear(&dir);
            }
            let body = recent::list_json(recent::data_dir().as_deref());
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("GET", "/api/model") => serve_model(stream, &request),
        ("GET", "/api/picture/whole") => serve_picture_whole(stream, &request),
        ("GET", "/api/themes") => http::respond(stream, 200, "application/json", themes_json().as_bytes()),
        ("GET", "/api/theme/preview") => serve_theme_preview(stream, &request),
        ("GET", "/api/proof") => serve_proof(stream, &request),
        ("POST", "/api/proof/text") => http::respond(
            stream,
            200,
            "application/json",
            proof::text_json(&String::from_utf8_lossy(&request.body)).as_bytes(),
        ),
        ("POST", "/api/proof/suggest") => http::respond(
            stream,
            200,
            "application/json",
            proof::suggest_json(&String::from_utf8_lossy(&request.body)).as_bytes(),
        ),
        ("POST", "/api/edit") => serve_edit(stream, &request),
        ("POST", "/api/save") => serve_save(stream),
        ("GET", "/api/save/bytes") => serve_save_bytes(stream, &request),
        ("POST", "/api/save/to") => serve_save_to(stream, &request),
        ("POST", "/api/save/here") => serve_save_here(stream, &request),
        ("POST", "/api/rename") => serve_rename(stream, &request),
        _ => http::respond(stream, 404, "text/plain; charset=utf-8", b"not found"),
    }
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
fn close_session() -> Result<(), String> {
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

/// `GET /api/themes` -- the engine's themes, as the picker lists them.
fn themes_json() -> String {
    let items: Vec<String> = xenon_core::themes::DECK_THEMES
        .iter()
        .map(|t| {
            let colors: Vec<String> = t.colors.iter().map(|c| format!(r#""{c}""#)).collect();
            format!(
                r#"{{"id":"{}","label":"{}","colors":[{}]}}"#,
                t.id,
                http::json_escape(t.label),
                colors.join(",")
            )
        })
        .collect();
    format!(r#"{{"themes":[{}]}}"#, items.join(","))
}

/// The picker's cards, each drawn once.
static THEME_CARDS: Mutex<std::collections::BTreeMap<&'static str, Vec<u8>>> =
    Mutex::new(std::collections::BTreeMap::new());

/// A small sample slide in one theme, drawn by the engine that will apply
/// it: heading, a line of text, a panel and three of the accents.
fn theme_card(theme: &'static xenon_core::themes::DeckTheme) -> Result<Vec<u8>, String> {
    let fail = |e: xenon_core::error::XnError| format!("{e}");
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").map_err(fail)?;
    engine
        .apply_transaction(&format!(r#"{{"ops":[{{"set_theme":{{"id":"{}"}}}}]}}"#, theme.id))
        .map_err(fail)?;
    let (w, h) = engine.slide_size_emu();
    let at = |x: i64, y: i64, cx: i64, cy: i64| {
        format!(
            r#""off_emu":{{"x":{},"y":{}}},"ext_emu":{{"cx":{},"cy":{}}}"#,
            w * x / 100,
            h * y / 100,
            w * cx / 100,
            h * cy / 100
        )
    };
    let mut pieces: Vec<(String, String)> = vec![
        ("rectangle".to_string(), at(10, 56, 48, 24)),
        ("textbox".to_string(), at(8, 12, 84, 24)),
        ("textbox".to_string(), at(9, 36, 84, 18)),
    ];
    for x in [64, 72, 80] {
        pieces.push(("rectangle".to_string(), at(x, 56, 6, 24)));
    }
    let words = ["", "Heading", "Your words here", "", "", ""];
    for (index, ((kind, place), word)) in pieces.iter().zip(words).enumerate() {
        let made = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"add_shape":{{"slide":0,"kind":"{kind}",{place},"text":"{word}"}}}}]}}"#
            ))
            .map_err(fail)?;
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .ok_or_else(|| "the sample shape was not made".to_string())?;
        let style = |colour: &str, size: u32, face: &str| {
            format!(
                r#"{{"set_run_style":{{"target":"{id}:p0:r0","size_centipt":{size},"color_rgb":"{colour}"}}}},{{"set_run_font":{{"target":"{id}:p0:r0","typeface":"{face}"}}}}"#
            )
        };
        let fill = |colour: &str| format!(r#"{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"{colour}"}}}}}}"#);
        let ops = match index {
            0 => fill(theme.colors[3]),
            1 => style(theme.colors[4], 9600, theme.heading),
            2 => style(theme.colors[0], 5400, theme.body),
            n => fill(theme.colors[n + 1]),
        };
        engine
            .apply_transaction(&format!(r#"{{"ops":[{ops}]}}"#))
            .map_err(fail)?;
    }
    engine.render_png(0, r#"{"scale":0.25}"#).map_err(fail)
}

/// `GET /api/theme/preview?id=` -- one card of the picker.
fn serve_theme_preview(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let Some(theme) = request
        .query
        .get("id")
        .and_then(|id| xenon_core::themes::deck_theme(id.as_str()))
    else {
        return http::respond(stream, 404, "application/json", br#"{"error":"no such theme"}"#);
    };
    let kept = THEME_CARDS.lock().ok().and_then(|cards| cards.get(theme.id).cloned());
    let png = match kept {
        Some(png) => png,
        None => match theme_card(theme) {
            Ok(png) => {
                if let Ok(mut cards) = THEME_CARDS.lock() {
                    cards.insert(theme.id, png.clone());
                }
                png
            }
            Err(why) => {
                let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
                return http::respond(stream, 500, "application/json", body.as_bytes());
            }
        },
    };
    http::respond(stream, 200, "image/png", &png)
}

/// Open the compiled-in [`BLANK_DECK`] as a new session.
///
/// Shares every line of [`open_deck`]'s publishing discipline through
/// [`adopt_session`] -- same render-cache generation bump, same stale
/// verify-job drop -- because a new deck invalidates exactly what a
/// different opened file does. The only difference is where the bytes came
/// from and what `path` the page is told.
///
/// # Errors
/// Only if the embedded template fails to open, which would mean the
/// compiled-in bytes are not a valid package -- a build-time mistake, not
/// anything a user can cause. The message says so rather than blaming the
/// caller.
fn open_blank_deck() -> Result<u32, String> {
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let engine = Engine::open(&blobs, "{}").map_err(|e| {
        format!("the compiled-in blank template did not open ({e}); this is a build defect")
    })?;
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
    *guard = Some(Session {
        path,
        engine,
        edited: false,
        staged: false,
        saved: false,
        on_disk,
        backed_up: false,
        title: None,
    });
    // A new deck invalidates any report the previous one produced.
    if let Ok(mut jobs) = VERIFY.lock() {
        jobs.job = None;
    }
    Ok(slide_count)
}

/// Open `path` through the real engine, replacing any current session.
///
/// Returns the slide count, or a human-readable message. The message is
/// built from the engine's own `XnError` (its `E_*` code and text) rather
/// than invented here -- SPEC-09 section 8 wants the real code surfaced,
/// not a paraphrase.
fn open_deck(path: &str) -> Result<u32, String> {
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
    let engine = {
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        Engine::open(&blobs, "{}").map_err(|e| format!("{e}"))?
    };
    // Publishing is [`adopt_session`]'s, shared with `/api/new`: the
    // cache-generation bump and the stale-verify-job drop are required
    // identically by both, and a second copy here is a second place for
    // one of them to be forgotten.
    let slide_count = adopt_session(path.to_string(), engine, Some(fingerprint(&bytes)))?;
    remember(path, slide_count, true);
    Ok(slide_count)
}

/// Put `path` at the front of the recent list ([`recent`]).
///
/// `wants_picture` asks [`serve_slide`] to keep its next small render of
/// the first slide as this entry's picture -- right for a file just opened,
/// whose renders ARE that file. A file just written by a save passes
/// `false` and offers the render it already has instead (see
/// [`serve_save_to`]).
///
/// Does nothing, quietly, when this machine has nowhere to keep a list.
fn remember(path: &str, slide_count: u32, wants_picture: bool) -> Option<String> {
    let dir = recent::data_dir()?;
    let key = recent::record(&dir, &recent::normalise(path), slide_count, recent::now_unix())?;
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
fn unsupported_reason(name: &str) -> Option<&'static str> {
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
fn deck_state_json() -> String {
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

/// `GET /api/slide?n=<0-based>&scale=<f>` -> **engine PNG bytes, verbatim**.
///
/// This is VV-INV-1's whole enforcement surface: the response body is
/// exactly what [`Engine::render_png`] returned, with no post-processing,
/// no re-encode, and no fallback drawing path if it fails. A render error
/// becomes a JSON error the page shows as text -- never a viewer-drawn
/// substitute image, which would be precisely the "second rendering
/// implementation" VV-INV-1 exists to forbid.
fn serve_slide(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let n: u32 = request
        .query
        .get("n")
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(0);
    // The engine validates `scale` against App K B.52's grammar itself; the
    // viewer only forwards it, defaulting to 1.0 when absent or unparseable
    // rather than second-guessing the engine's own range rules.
    let scale = request
        .query
        .get("scale")
        .and_then(|raw| raw.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0);

    // Cache key uses exact scale bits, so 0.28 and 1.0 are distinct entries
    // and no float-equality fuzziness can serve the wrong resolution.
    let key = (n, scale.to_bits());

    // Probe FIRST, under the cache's own short-lived lock -- a hit never
    // waits on an in-flight render.
    let generation = match RENDER_CACHE.lock() {
        Ok(cache) => match cache.as_ref() {
            Some(c) => {
                if let Some(png) = c.entries.get(&key) {
                    let png = png.clone();
                    drop(cache);
                    return http::respond(stream, 200, "image/png", &png);
                }
                c.generation
            }
            None => 0,
        },
        Err(_) => {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"render cache lock poisoned"}"#,
            )
        }
    };

    let rendered = {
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
        let opts = format!(r#"{{"scale":{scale}}}"#);
        session.engine.render_png(n, &opts)
    };

    match rendered {
        Ok(png) => {
            // Store only if the deck has not changed under us -- the
            // generation check is what makes the split-lock design safe
            // rather than merely fast.
            let mut still_current = false;
            if let Ok(mut cache) = RENDER_CACHE.lock() {
                if let Some(c) = cache.as_mut() {
                    if c.generation == generation {
                        still_current = true;
                        if c.bytes_held.saturating_add(png.len()) > MAX_CACHE_BYTES {
                            c.entries.clear();
                            c.bytes_held = 0;
                        }
                        c.bytes_held = c.bytes_held.saturating_add(png.len());
                        c.entries.insert(key, png.clone());
                    }
                }
            }
            // The first small render of slide 1 after a file is opened is
            // kept as that file's picture on the start page -- these same
            // bytes, unmodified (see [`THUMB_WANTED`]).
            if still_current && n == 0 && scale <= THUMB_MAX_SCALE {
                let wanted = THUMB_WANTED.lock().ok().and_then(|mut slot| slot.take());
                if let (Some(key), Some(dir)) = (wanted, recent::data_dir()) {
                    recent::store_thumb(&dir, &key, &png);
                }
            }
            http::respond(stream, 200, "image/png", &png)
        }
        // `XnError::record()` is the engine's own canonical error-0.1 JSON
        // (API-REQ-27). Forwarding it verbatim means the page shows the
        // real `E_*` code and stage rather than a viewer paraphrase.
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// `GET /api/verify` -> **[`Engine::verify`]'s canonical JSON, byte-for-byte**.
///
/// This is VV-INV-3's enforcement surface. The viewer does not parse,
/// re-score, re-order, summarize, or drop anything from the report before
/// sending it; the page's own severity filter operates on the whole report
/// client-side, and any future export path must send these same bytes.
fn serve_verify(stream: &mut TcpStream) -> std::io::Result<()> {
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

    match session.engine.verify("{}") {
        Ok(report) => http::respond(stream, 200, "application/json", report.as_bytes()),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

// ---------------------------------------------------------------------------
// The polled verify job.
//
// `Engine::verify` on a real deck is a tens-of-seconds call. Served
// synchronously it gives a browser one blocked request and nothing else --
// no way for the page (or the user) to distinguish "still working" from
// "wedged". The four endpoints below run the *same call* on a worker thread
// and expose its liveness, without touching the bytes it produces.
// ---------------------------------------------------------------------------

/// `POST /api/verify/start` -> `{"job":n,"state":"running","elapsed_ms":m}`.
///
/// Idempotent while a job is in flight: a second press returns the running
/// job rather than queuing a second `Engine::verify` behind the first.
fn serve_verify_start(stream: &mut TcpStream) -> std::io::Result<()> {
    // Decide under the lock, write after releasing it -- the same discipline
    // `serve_verify_result` explains at length.
    let (id, already_running) = {
        let Ok(mut jobs) = VERIFY.lock() else {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"verify job lock poisoned"}"#,
            );
        };
        let running = jobs.job.as_ref().is_some_and(|job| job.outcome.is_none());
        if running {
            match jobs.job.as_ref() {
                Some(job) => (
                    job.id,
                    Some(format!(
                        r#"{{"job":{},"state":"running","elapsed_ms":{}}}"#,
                        job.id,
                        millis(job.started.elapsed())
                    )),
                ),
                // Unreachable: `running` was computed from this same field
                // under this same lock.
                None => (0, Some(r#"{"error":"verify job vanished"}"#.to_string())),
            }
        } else {
            let id = jobs.next_id;
            jobs.next_id = jobs.next_id.saturating_add(1);
            jobs.job = Some(VerifyJob {
                id,
                started: Instant::now(),
                cancel: None,
                cancel_requested: false,
                outcome: None,
                elapsed_ms: 0,
            });
            (id, None)
        }
    };
    if let Some(body) = already_running {
        return http::respond(stream, 200, "application/json", body.as_bytes());
    }

    if let Err(e) = std::thread::Builder::new()
        .name(format!("xenon-viewer-verify-{id}"))
        .spawn(move || run_verify_job(id))
    {
        // Leaving the job marked "running" forever would be the one failure
        // mode this whole endpoint exists to abolish.
        if let Ok(mut jobs) = VERIFY.lock() {
            jobs.job = None;
        }
        let body = format!(
            r#"{{"error":"cannot spawn the verify worker thread: {}"}}"#,
            http::json_escape(&e.to_string())
        );
        return http::respond(stream, 500, "application/json", body.as_bytes());
    }

    let body = format!(r#"{{"job":{id},"state":"running","elapsed_ms":0}}"#);
    http::respond(stream, 200, "application/json", body.as_bytes())
}

/// The worker body. Takes [`SESSION`], publishes the engine's own cancel
/// handle under [`VERIFY`] (the one place both locks are held, and in the
/// documented order), then makes exactly one `Engine::verify` call and
/// stores its result **unmodified**.
fn run_verify_job(id: u64) {
    let outcome = {
        let mut guard = match SESSION.lock() {
            Ok(g) => g,
            Err(_) => {
                finish_verify_job(
                    id,
                    VerifyOutcome::ViewerError(r#"{"error":"session lock poisoned"}"#.to_string()),
                );
                return;
            }
        };
        let Some(session) = guard.as_mut() else {
            finish_verify_job(
                id,
                VerifyOutcome::ViewerError(r#"{"error":"no deck open"}"#.to_string()),
            );
            return;
        };

        // Publish the handle so `/api/verify/cancel` can reach a call that
        // is holding `SESSION`; and honour a cancel that arrived while this
        // thread was still queued behind another engine call. The engine's
        // epoch model makes a *pre-emptive* cancel a no-op by construction
        // (`verify` snapshots its token at entry, after any earlier
        // increment), so a cancel seen here has to mean "do not start"
        // rather than "start and immediately stop".
        let proceed = match VERIFY.lock() {
            Ok(mut jobs) => match jobs.job.as_mut().filter(|j| j.id == id) {
                Some(job) if job.cancel_requested => false,
                Some(job) => {
                    job.cancel = Some(session.engine.cancel_handle());
                    true
                }
                // Superseded by a newer job (or by a fresh `open`): drop
                // this one on the floor rather than burn 33 s on a report
                // nobody will read.
                None => return,
            },
            Err(_) => false,
        };
        if !proceed {
            finish_verify_job(
                id,
                VerifyOutcome::ViewerError(
                    r#"{"error":"verify was cancelled before the engine call started"}"#
                        .to_string(),
                ),
            );
            return;
        }

        match session.engine.verify("{}") {
            Ok(report) => VerifyOutcome::EngineReport(report),
            // `record()` borrows from the `XnError`, which does not outlive
            // this scope; the job stores the same characters, and the
            // endpoint writes them back out unchanged.
            Err(e) => VerifyOutcome::EngineError(e.record().to_string()),
        }
    };
    finish_verify_job(id, outcome);
}

fn finish_verify_job(id: u64, outcome: VerifyOutcome) {
    if let Ok(mut jobs) = VERIFY.lock() {
        if let Some(job) = jobs.job.as_mut().filter(|j| j.id == id) {
            job.elapsed_ms = millis(job.started.elapsed());
            job.outcome = Some(outcome);
            job.cancel = None;
        }
    }
}

/// `GET /api/verify/status` -> the job's liveness, and **only** its
/// liveness. Note what is deliberately absent: any excerpt, count, or
/// summary of the report. The page learns the report's shape by parsing the
/// verbatim bytes it fetches from `/api/verify/result`, never from a
/// server-side precis that could disagree with them.
fn verify_status_json() -> String {
    let Ok(jobs) = VERIFY.lock() else {
        return r#"{"state":"error","error":"verify job lock poisoned"}"#.to_string();
    };
    let Some(job) = jobs.job.as_ref() else {
        return r#"{"state":"idle"}"#.to_string();
    };
    match job.outcome.as_ref() {
        None => format!(
            r#"{{"job":{},"state":"running","elapsed_ms":{},"cancel_requested":{}}}"#,
            job.id,
            millis(job.started.elapsed()),
            job.cancel_requested
        ),
        Some(VerifyOutcome::EngineReport(report)) => format!(
            r#"{{"job":{},"state":"done","elapsed_ms":{},"byte_len":{}}}"#,
            job.id,
            job.elapsed_ms,
            report.len()
        ),
        Some(VerifyOutcome::EngineError(_)) => format!(
            r#"{{"job":{},"state":"failed","elapsed_ms":{}}}"#,
            job.id, job.elapsed_ms
        ),
        Some(VerifyOutcome::ViewerError(_)) => format!(
            r#"{{"job":{},"state":"viewer_error","elapsed_ms":{}}}"#,
            job.id, job.elapsed_ms
        ),
    }
}

/// `GET /api/verify/result[?job=n]` -> **[`Engine::verify`]'s own JSON,
/// byte-for-byte**, exactly as `GET /api/verify` would have returned it.
///
/// This is the second half of VV-INV-3's enforcement surface (the first
/// being [`serve_verify`]). The stored `String` is written to the socket
/// with no re-encode and no envelope;
/// `served_job_result_is_byte_identical_to_engine_verify` compares these
/// bytes, read back off a real socket, against an independent engine's
/// `verify` output.
///
/// The body is copied out **before** the lock is released and the socket is
/// touched. That ordering is not fussiness: the report is ~1 MB, a client
/// that drains the socket slowly would otherwise hold [`VERIFY`] for as long
/// as it takes to read, and the requests it would block are precisely the
/// `/api/verify/status` polls this endpoint exists to coexist with. One
/// megabyte of `memcpy` is cheap; a progress endpoint that stalls behind a
/// slow reader would reintroduce the defect this whole design removes.
fn serve_verify_result(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let want = request
        .query
        .get("job")
        .and_then(|raw| raw.parse::<u64>().ok());

    let (status, body) = {
        let Ok(jobs) = VERIFY.lock() else {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"verify job lock poisoned"}"#,
            );
        };
        let Some(job) = jobs.job.as_ref() else {
            return http::respond(
                stream,
                400,
                "application/json",
                br#"{"error":"no verify job has been started"}"#,
            );
        };
        // A stale poll must not be answered with a newer job's report.
        match want {
            Some(want) if want != job.id => (
                400,
                format!(
                    r#"{{"error":"job {want} is not the current job ({})"}}"#,
                    job.id
                )
                .into_bytes(),
            ),
            _ => match job.outcome.as_ref() {
                None => (
                    202,
                    format!(
                        r#"{{"job":{},"state":"running","elapsed_ms":{}}}"#,
                        job.id,
                        millis(job.started.elapsed())
                    )
                    .into_bytes(),
                ),
                Some(VerifyOutcome::EngineReport(report)) => (200, report.as_bytes().to_vec()),
                Some(VerifyOutcome::EngineError(record)) => (400, record.as_bytes().to_vec()),
                Some(VerifyOutcome::ViewerError(envelope)) => (400, envelope.as_bytes().to_vec()),
            },
        }
    };
    http::respond(stream, status, "application/json", &body)
}

/// `POST /api/verify/cancel` -> increments the running engine's cancellation
/// epoch (API-REQ-24), which `verify_package_cancellable` observes at its
/// `"verify.slide_boundary"` poll point and turns into the engine's own
/// `E_CANCELLED` record.
///
/// `engine_call_signalled` is reported honestly: `false` means the worker
/// had not yet reached the engine (it is still queued behind another
/// `&mut self` call), in which case the request is recorded and the worker
/// declines to start rather than pretending a cancel was delivered.
fn serve_verify_cancel(stream: &mut TcpStream) -> std::io::Result<()> {
    // Decide under the lock, write after releasing it.
    let (status, body) = {
        let Ok(mut jobs) = VERIFY.lock() else {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"verify job lock poisoned"}"#,
            );
        };
        let Some(job) = jobs.job.as_mut() else {
            return http::respond(
                stream,
                400,
                "application/json",
                br#"{"error":"no verify job has been started"}"#,
            );
        };
        if job.outcome.is_some() {
            (
                400,
                format!(
                    r#"{{"job":{},"error":"that verify job has already finished"}}"#,
                    job.id
                ),
            )
        } else {
            job.cancel_requested = true;
            let signalled = match job.cancel.as_ref() {
                Some(handle) => {
                    handle.cancel();
                    true
                }
                None => false,
            };
            (
                200,
                format!(
                    r#"{{"job":{},"cancel_requested":true,"engine_call_signalled":{}}}"#,
                    job.id, signalled
                ),
            )
        }
    };
    http::respond(stream, status, "application/json", body.as_bytes())
}

// ===========================================================================
// Filesystem browsing: "open any deck on this machine" without a path box.
// ===========================================================================

/// Extensions this viewer offers to open, lowercase, no dot.
///
/// All four are PresentationML packages the engine's own `Engine::open`
/// accepts as OPC zips. `.ppt` (the pre-2007 binary format) is deliberately
/// absent: this engine reads OOXML, and listing a file it will certainly
/// refuse would be an invitation to a confusing error rather than a
/// convenience.
const DECK_EXTENSIONS: &[&str] = &["pptx", "pptm", "ppsx", "potx"];

fn is_deck_name(name: &str) -> bool {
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
fn strip_verbatim_prefix(raw: &str) -> String {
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
/// VV-INV-2 pins ([`serve`]), so its reach is the reach the person sitting
/// at this machine already has through any file dialog. That is the whole
/// justification -- it is a file picker for a local tool, not a remote
/// filesystem API, and it must not become one if this listener ever stops
/// being loopback-only.
///
/// An unreadable directory is reported as an `error` field *alongside* the
/// roots, not as an HTTP failure: a permission-denied folder is a normal
/// thing to click on while browsing, and the picker has to stay usable.
fn serve_browse(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let requested = request.query.get("path").map_or("", String::as_str).trim();

    let mut out = String::from(r#"{"browse_version":"0.1","roots":["#);
    for (i, (label, path)) in browse_roots().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"label":"{}","path":"{}"}}"#,
            http::json_escape(label),
            http::json_escape(path)
        ));
    }
    out.push(']');

    if requested.is_empty() {
        out.push_str(r#","path":"","parent":null,"dirs":[],"decks":[],"others":[]}"#);
        return http::respond(stream, 200, "application/json", out.as_bytes());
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

    let entries = match std::fs::read_dir(&shown) {
        Ok(entries) => entries,
        Err(e) => {
            out.push_str(&format!(
                r#","dirs":[],"decks":[],"others":[],"error":"{}"}}"#,
                http::json_escape(&format!("cannot list {shown:?}: {e}"))
            ));
            return http::respond(stream, 200, "application/json", out.as_bytes());
        }
    };

    // Collected then sorted: `read_dir` order is filesystem order, which is
    // neither stable nor alphabetical, and a picker whose rows move between
    // visits is a picker nobody trusts. `Vec` + `sort`, not a hashed
    // container -- this workspace's determinism lint bans those outright.
    let mut dirs: Vec<(String, String)> = Vec::new();
    let mut decks: Vec<(String, String, u64)> = Vec::new();
    // Presentations in a format this engine does not read. Listed, greyed,
    // with the reason -- because the alternative is a person staring at a
    // folder they KNOW holds their slides and being shown nothing.
    let mut others: Vec<(String, &'static str)> = Vec::new();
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
            Ok(t) if t.is_dir() => dirs.push((name, full)),
            Ok(t) if t.is_file() && is_deck_name(&name) => {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                decks.push((name, full, size));
            }
            Ok(t) if t.is_file() => {
                if let Some(why) = unsupported_reason(&name) {
                    others.push((name, why));
                }
            }
            _ => {}
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    decks.sort_by_key(|a| a.0.to_lowercase());
    others.sort_by_key(|a| a.0.to_lowercase());

    out.push_str(r#","dirs":["#);
    for (i, (name, path)) in dirs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"name":"{}","path":"{}"}}"#,
            http::json_escape(name),
            http::json_escape(path)
        ));
    }
    out.push_str(r#"],"decks":["#);
    for (i, (name, path, size)) in decks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"name":"{}","path":"{}","size":{}}}"#,
            http::json_escape(name),
            http::json_escape(path),
            size
        ));
    }
    out.push_str(r#"],"others":["#);
    for (i, (name, why)) in others.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"name":"{}","why":"{}"}}"#,
            http::json_escape(name),
            http::json_escape(why)
        ));
    }
    out.push_str("]}");
    http::respond(stream, 200, "application/json", out.as_bytes())
}

/// `GET /api/recent/thumb?key=<16 hex>` -> the picture kept for that
/// recent-list entry: **engine PNG bytes, exactly as [`serve_slide`] sent
/// them the day they were rendered** (VV-INV-1 -- stored, never redrawn).
///
/// Addressed by [`recent::key_of`], not by path, so the request names
/// nothing but a 16-digit hex file inside the viewer's own data folder.
fn serve_recent_thumb(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let key = request.query.get("key").map_or("", String::as_str);
    let png = recent::data_dir().and_then(|dir| recent::thumb(&dir, key));
    match png {
        Some(png) => http::respond(stream, 200, "image/png", &png),
        None => http::respond(stream, 404, "text/plain; charset=utf-8", b"no picture"),
    }
}

// ===========================================================================
// Model view + mutation: SPEC-09's editing surface, over the engine's own
// frozen `model_view` / `apply_transaction` calls and nothing else.
// ===========================================================================

/// `GET /api/model?q=<url-encoded query json>` -> **[`Engine::model_view`]'s
/// JSON, byte-for-byte**.
///
/// Same posture as [`serve_verify`]: the query string is forwarded to the
/// engine unexamined and the engine's answer is forwarded back unexamined.
/// The viewer does not know what a valid query kind is and must not learn --
/// `model_view` owns that grammar, and a viewer-side allowlist would go
/// stale the moment the engine grew a kind.
fn serve_model(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let query = request.query.get("q").map_or("{}", String::as_str);
    let answered = {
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
        session.engine.model_view(query)
    };
    match answered {
        Ok(json) => http::respond(stream, 200, "application/json", json.as_bytes()),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// `GET /api/picture/whole?id=<object id>` -> a picture's WHOLE image,
/// uncropped, as a PNG at most 1600 pixels on its longer side: what the
/// crop view shows faintly round the part the frame keeps. `404` when
/// the picture's image is not one the engine can decode (the slide shows
/// a placeholder for those); the crop view then shows a plain box.
///
/// Reads only, and is not the slide: the slide on screen is still the
/// engine's own picture (VV-INV-1), and this image is editor chrome over
/// it for as long as the crop is being changed.
fn serve_picture_whole(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let id = request.query.get("id").map_or("", String::as_str);
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"id must be an object id"}"#,
        );
    }
    let answered = {
        let guard = match SESSION.lock() {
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
        let Some(session) = guard.as_ref() else {
            return http::respond(
                stream,
                400,
                "application/json",
                br#"{"error":"no deck open"}"#,
            );
        };
        session.engine.picture_source_png(id, 1600)
    };
    match answered {
        Ok(Some(png)) => http::respond(stream, 200, "image/png", &png),
        Ok(None) => http::respond(
            stream,
            404,
            "application/json",
            br#"{"error":"this picture's image is not one that can be shown"}"#,
        ),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// `GET /api/proof?n=<slide>` -> the spelling and grammar mistakes on a
/// slide, each with the boxes the engine drew those words in
/// ([`proof::slide_json`]). Reads only: the document, the render cache and
/// the saved file are none of them touched, which is why the lines can
/// appear in the editor and nowhere else.
///
/// The engine is held just long enough to lay the text out; the checking
/// is done after it is let go.
fn serve_proof(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let refuse = |stream: &mut TcpStream, body: &[u8]| {
        http::respond(stream, 400, "application/json", body)
    };
    let Some(slide) = request.query.get("n").and_then(|n| n.parse::<u32>().ok()) else {
        return refuse(stream, br#"{"error":"n must be a slide number"}"#);
    };
    let layout = {
        let Ok(guard) = SESSION.lock() else {
            return http::respond(
                stream,
                500,
                "application/json",
                br#"{"error":"session lock poisoned"}"#,
            );
        };
        let Some(session) = guard.as_ref() else {
            return refuse(stream, br#"{"error":"no deck open"}"#);
        };
        session.engine.slide_text_layout(slide)
    };
    match layout {
        Ok(layout) => http::respond(
            stream,
            200,
            "application/json",
            proof::slide_json(&layout).as_bytes(),
        ),
        Err(e) => refuse(stream, e.record().as_bytes()),
    }
}

/// `POST /api/edit` (body = a DM-REQ-17 transaction) ->
/// **[`Engine::apply_transaction`]'s result JSON, byte-for-byte**.
///
/// **The viewer composes no transaction of its own.** The body is whatever
/// the page sent, forwarded unparsed; the op set, the target grammar and the
/// `E_INVALID_ARG`/`E_MUTATION_REJECTED` split are all
/// `xenon_core::transaction`'s, and every refusal reaches the page as the
/// engine's own `error-0.1` record. A viewer that pre-validated ops would
/// be maintaining a second, drifting copy of a grammar the engine already
/// owns.
///
/// **The cache invalidation is the part that is easy to get wrong.** A
/// successful transaction changes the document, so every PNG in
/// [`RENDER_CACHE`] is now a picture of a document that no longer exists.
/// The generation is bumped and the map dropped on the success path --
/// exactly what [`open_deck`] does for a deck swap, for exactly the same
/// reason. The bump happens *after* the engine call returns `Ok`, so a
/// rejected transaction (which `apply_transaction` rolls back whole, per
/// DM-REQ-18) leaves the cache intact rather than throwing away renders
/// that are still correct.
///
/// Any in-flight or finished verify job is dropped for the same reason: a
/// report describes the document as it was, and letting the page keep
/// showing it beside an edited slide would be the quiet staleness VV-INV-3
/// exists to prevent.
fn serve_edit(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let txn = String::from_utf8_lossy(&request.body).to_string();
    let applied = {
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
        let applied = session.engine.apply_transaction(&txn);
        if applied.is_ok() {
            // Edited, unless the document is now byte for byte the one
            // that was opened: after "Discard all changes" (`reset_all`),
            // or after undoing every step.
            session.edited = !session.engine.is_as_opened();
            session.staged = false;
            session.saved = false;
        }
        applied
    };

    match applied {
        Ok(result) => {
            invalidate_renders();
            if let Ok(mut jobs) = VERIFY.lock() {
                jobs.job = None;
            }
            http::respond(stream, 200, "application/json", result.as_bytes())
        }
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// Drop every cached render and bump the generation, so an in-flight render
/// started against the previous document refuses to store its result.
///
/// Shared by [`serve_edit`] and [`open_deck`]'s deck swap; the two have the
/// same requirement for the same reason, and having written it twice once
/// already is how the second copy would have drifted.
fn invalidate_renders() {
    // Whatever is rendered from here on is no longer a picture of the file
    // that was opened, so the recent list must not keep one.
    if let Ok(mut wanted) = THUMB_WANTED.lock() {
        *wanted = None;
    }
    if let Ok(mut cache) = RENDER_CACHE.lock() {
        let next = cache.as_ref().map_or(1, |c| c.generation.wrapping_add(1));
        *cache = Some(RenderCache {
            generation: next,
            bytes_held: 0,
            entries: BTreeMap::new(),
        });
    }
}

/// The most recent [`Engine::serialize`] output, held between the two halves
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
/// The `loss` value is [`Engine::serialize`]'s own second return value
/// inlined unparsed. A viewer that summarized the loss summary would be
/// deciding on a user's behalf which losses matter, which is precisely the
/// judgement App. L C.2 puts in the engine's hands.
fn serve_save(stream: &mut TcpStream) -> std::io::Result<()> {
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
fn serve_save_bytes(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' })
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
/// is first kept in the backups folder ([`backup_before_overwrite`]), the
/// new one goes in whole or not at all ([`write_over`]), and the replaced
/// file becomes this deck's own, where Ctrl+S and saving automatically
/// write from then on.
fn serve_save_to(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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
    if path.exists() {
        // Replacing a file the person named, after the page asked them:
        // the old one is kept in the backups folder, the new one goes in
        // whole or not at all, and from now on it is this deck's file.
        if let Err(why) = backup_before_overwrite(&path).and_then(|_| write_over(&path, &bytes)) {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            return http::respond(stream, 400, "application/json", body.as_bytes());
        }
        let slides = match SESSION.lock() {
            Ok(mut guard) => guard.as_mut().map(|session| {
                session.saved = session.staged;
                if session.staged {
                    session.path.clone_from(&target);
                    session.on_disk = Some(fingerprint(&bytes));
                    session.backed_up = true;
                }
                session.engine.slide_count()
            }),
            Err(_) => None,
        };
        if let Some(n) = slides {
            remember(&target, n, true);
        }
        let body = format!(
            r#"{{"written":"{}","bytes":{},"replaced":true}}"#,
            http::json_escape(&target),
            bytes.len()
        );
        return http::respond(stream, 200, "application/json", body.as_bytes());
    }

    match std::fs::write(&path, &bytes) {
        Ok(()) => {
            if let Ok(mut guard) = SESSION.lock() {
                if let Some(session) = guard.as_mut() {
                    session.saved = session.staged;
                    // A deck that had no file now has one: this is where
                    // Ctrl+S saves it from here on ("Save as").
                    if session.path == UNSAVED_PATH && session.staged {
                        session.path.clone_from(&target);
                        session.on_disk = Some(fingerprint(&bytes));
                        // Nothing was there before: nothing to keep.
                        session.backed_up = true;
                    }
                }
            }
            // A file written here is a file this person made here: it
            // belongs on the start page as much as one they opened. Its
            // picture is the small first-slide render already in the cache,
            // if there is one -- the cache is emptied by every edit, so
            // whatever it holds shows the document that was just saved.
            let slides = SESSION
                .lock()
                .ok()
                .and_then(|guard| guard.as_ref().map(|s| s.engine.slide_count()));
            if let Some(key) = slides.and_then(|n| remember(&target, n, false)) {
                let cached = RENDER_CACHE.lock().ok().and_then(|cache| {
                    cache.as_ref().and_then(|c| {
                        c.entries
                            .iter()
                            .find(|((slide, bits), _)| {
                                *slide == 0 && f64::from_bits(*bits) <= THUMB_MAX_SCALE
                            })
                            .map(|(_, png)| png.clone())
                    })
                });
                if let (Some(png), Some(dir)) = (cached, recent::data_dir()) {
                    recent::store_thumb(&dir, &key, &png);
                }
            }
            let body = format!(
                r#"{{"written":"{}","bytes":{}}}"#,
                http::json_escape(&target),
                bytes.len()
            );
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        Err(e) => {
            let body = format!(
                r#"{{"error":"{}"}}"#,
                http::json_escape(&format!("cannot write {target:?}: {e}"))
            );
            http::respond(stream, 400, "application/json", body.as_bytes())
        }
    }
}

/// `POST /api/save/here` -> the document as it is now, written over the
/// file it was opened from: what Ctrl+S does. A body of `replace` writes
/// even when the file has changed since.
///
/// **The one route that replaces a file, and only that file.** It takes no
/// path: the destination is the session's own, so it cannot be pointed at
/// anything else. The first write over it in a session keeps a copy of the
/// file as it was in the backups folder ([`backup_before_overwrite`]).
///
/// **Three guards.** A deck with no file yet is a 409 with `"choose":true`
/// (the page asks where). A file that no longer holds what this session
/// last read or wrote -- PowerPoint saved over it, say -- is a 409 with
/// `"changed":true` unless the body says `replace`, so nobody's work is
/// replaced unasked. And the write is to a temporary file beside it, then
/// a rename over the original, so a failure part-way (a full disk, a file
/// held open by another program) leaves the original as it was.
fn serve_save_here(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let replace = String::from_utf8_lossy(&request.body).trim() == "replace";
    let mut guard = match SESSION.lock() {
        Ok(g) => g,
        Err(_) => {
            return http::respond(stream, 500, "application/json", br#"{"error":"session lock poisoned"}"#)
        }
    };
    let Some(session) = guard.as_mut() else {
        return http::respond(stream, 400, "application/json", br#"{"error":"no deck open"}"#);
    };
    if session.path == UNSAVED_PATH {
        return http::respond(
            stream,
            409,
            "application/json",
            br#"{"error":"this presentation has no file yet","choose":true}"#,
        );
    }
    let path = PathBuf::from(&session.path);
    if !replace {
        if let Ok(now) = std::fs::read(&path) {
            if session.on_disk != Some(fingerprint(&now)) {
                return http::respond(
                    stream,
                    409,
                    "application/json",
                    br#"{"error":"the file has been changed by another program since it was opened here","changed":true}"#,
                );
            }
        }
    }
    let (bytes, _loss) = match session.engine.serialize() {
        Ok(done) => done,
        Err(e) => return http::respond(stream, 400, "application/json", e.record().as_bytes()),
    };
    if !session.backed_up {
        if let Err(why) = backup_before_overwrite(&path) {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
            return http::respond(stream, 400, "application/json", body.as_bytes());
        }
        session.backed_up = true;
    }
    if let Err(why) = write_over(&path, &bytes) {
        let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&why));
        return http::respond(stream, 400, "application/json", body.as_bytes());
    }
    session.on_disk = Some(fingerprint(&bytes));
    session.saved = true;
    let target = session.path.clone();
    let slides = session.engine.slide_count();
    drop(guard);
    remember(&target, slides, true);
    let body = format!(
        r#"{{"written":"{}","bytes":{}}}"#,
        http::json_escape(&target),
        bytes.len()
    );
    http::respond(stream, 200, "application/json", body.as_bytes())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Serialises every test that touches the process-wide [`SESSION`] /
    /// [`RENDER_CACHE`] globals. Without it these are genuinely racy: each
    /// opens a deck then reads back global state, so a sibling opening a
    /// different deck in between makes the read someone else's session.
    /// They happened to pass under cargo's default thread pool, which is
    /// exactly the luck that becomes an intermittent CI failure later.
    static GLOBAL_STATE: Mutex<()> = Mutex::new(());

    fn lock_globals() -> std::sync::MutexGuard<'static, ()> {
        GLOBAL_STATE.lock().unwrap_or_else(|e| e.into_inner())
    }
    use std::io::Read;
    use std::sync::MutexGuard;
    use std::time::Duration;

    /// [`SESSION`] and [`VERIFY`] are process-wide, and `cargo test` runs
    /// this module's tests in parallel threads of one process. Without this,
    /// one test's `open_deck` replaces the deck another test is mid-way
    /// through verifying. Every test that touches either static takes this
    /// first.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn exclusive() -> MutexGuard<'static, ()> {
        // A panicking test poisons the lock; the next test should still run
        // and report its own failure rather than inheriting that one.
        TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn corpus(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    /// Bind port 0 on loopback and run the *real* [`serve_on`] loop over it,
    /// so the endpoint tests below exercise routing, threading, and the HTTP
    /// framing rather than calling handlers directly. The thread is never
    /// joined -- the loop only ends with the process.
    fn start_test_server() -> u16 {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .expect("bind an ephemeral loopback port");
        let port = listener.local_addr().expect("local_addr").port();
        std::thread::spawn(move || {
            let _ = serve_on(&listener);
        });
        port
    }

    /// One request, one response, read to EOF (every response this crate
    /// writes sets `Connection: close`). Returns the status code and the
    /// raw body bytes -- *bytes*, because the whole point of the byte
    /// equality test below is that nothing re-encodes the report.
    fn http_call(port: u16, method: &str, target: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            .expect("connect to the test server");
        let request =
            format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).expect("write request");
        stream.flush().expect("flush request");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let sep = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a response with a header terminator");
        let head = String::from_utf8_lossy(&raw[..sep]).into_owned();
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("a status code on the response line");
        (status, raw[sep + 4..].to_vec())
    }

    /// Poll `/api/verify/status` the way the page does until the job leaves
    /// `"running"`, and return the final status body.
    fn poll_until_terminal(port: u16) -> String {
        for _ in 0..4000 {
            let (code, body) = http_call(port, "GET", "/api/verify/status");
            assert_eq!(code, 200, "status endpoint must always answer");
            let status = String::from_utf8_lossy(&body).into_owned();
            if !status.contains(r#""state":"running""#) {
                return status;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the verify job never left the running state");
    }

    fn job_id_of(body: &[u8]) -> u64 {
        let text = String::from_utf8_lossy(body).into_owned();
        let tail = text
            .split(r#""job":"#)
            .nth(1)
            .expect("a job id in the body");
        tail.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .expect("the job id parses")
    }

    /// Opening a real corpus deck through this crate's own entry point
    /// reports the engine's own slide count -- proving the viewer is
    /// reading a real package, not a stub.
    /// [`http_call`] with a request body, for the `POST` endpoints.
    fn http_post(port: u16, target: &str, body: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            .expect("connect to the test server");
        let request = format!(
            "POST {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).expect("write request");
        stream.flush().expect("flush request");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let sep = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a response with a header terminator");
        let head = String::from_utf8_lossy(&raw[..sep]).into_owned();
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("a status code on the response line");
        (status, raw[sep + 4..].to_vec())
    }

    /// The first `"object_id"` in a `"kind":"slide"` model view -- enough to
    /// aim a real transaction at a real shape without hardcoding a hash that
    /// a fixture change would silently invalidate.
    fn first_shape_id(body: &str) -> String {
        let shapes = body
            .split_once(r#""shapes":["#)
            .map(|(_, rest)| rest)
            .expect("a slide model view names a shapes array");
        let at = shapes
            .find(r#""object_id":""#)
            .expect("at least one shape on the fixture's first slide");
        let rest = &shapes[at + r#""object_id":""#.len()..];
        let end = rest.find('"').expect("a terminated object_id");
        rest[..end].to_string()
    }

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

    /// `/api/model` is a passthrough: the body is `Engine::model_view`'s own
    /// string, byte for byte.
    #[test]
    fn served_model_view_is_the_engines_own_answer_verbatim() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");

        let query = r#"{"kind":"slide","index":0}"#;
        let (code, served) = http_call(
            port,
            "GET",
            &format!("/api/model?q={}", percent_encode_for_test(query)),
        );
        assert_eq!(code, 200);

        let direct = {
            let mut guard = SESSION.lock().expect("session lock");
            let session = guard.as_mut().expect("an open session");
            session.engine.model_view(query).expect("a slide model view")
        };
        assert_eq!(
            String::from_utf8_lossy(&served),
            direct,
            "the endpoint must not reshape the engine's own JSON"
        );
    }

    /// A query the engine refuses comes back as the engine's own `error-0.1`
    /// record, not a viewer paraphrase.
    #[test]
    fn a_refused_model_query_forwards_the_engines_own_error_record() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");

        let (code, body) = http_call(
            port,
            "GET",
            &format!(
                "/api/model?q={}",
                percent_encode_for_test(r#"{"kind":"not-a-real-kind"}"#)
            ),
        );
        let text = String::from_utf8_lossy(&body).into_owned();
        assert_eq!(code, 400, "{text}");
        assert!(text.contains(r#""error_version""#), "{text}");
        assert!(text.contains("E_"), "the real E_* code survives: {text}");
    }

    /// The load-bearing correctness property of the editing surface: a
    /// successful transaction must invalidate every cached render.
    ///
    /// Without it the page would keep being served a PNG of the document as
    /// it was before the edit -- the exact staleness the cache's generation
    /// counter exists to prevent, and one that would look like "the edit did
    /// nothing" rather than like a caching bug.
    #[test]
    fn an_applied_transaction_invalidates_every_cached_render() {
        let _guard = lock_globals();
        let port = start_test_server();
        // `one-title`, not `three-slides`: the latter's first slide has an
        // empty shape tree, so there would be nothing to aim a transaction
        // at and the test would prove nothing about mutation.
        open_deck(&corpus("one-title.pptx").to_string_lossy())
            .expect("the smoke fixture must open");

        // Warm the cache, and keep the bytes to compare against.
        let (code, before) = http_call(port, "GET", "/api/slide?n=0&scale=1");
        assert_eq!(code, 200);
        let generation_before = RENDER_CACHE
            .lock()
            .expect("cache lock")
            .as_ref()
            .map(|c| c.generation)
            .expect("a cache after a render");
        assert!(
            RENDER_CACHE
                .lock()
                .expect("cache lock")
                .as_ref()
                .is_some_and(|c| !c.entries.is_empty()),
            "the render must have been cached for this test to mean anything"
        );

        // A real edit through the real grammar, aimed at a real shape.
        let (_, slide) = http_call(
            port,
            "GET",
            &format!(
                "/api/model?q={}",
                percent_encode_for_test(r#"{"kind":"slide","index":0}"#)
            ),
        );
        let shape = first_shape_id(&String::from_utf8_lossy(&slide));
        let txn = format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{shape}","off_emu":{{"x":123456,"y":234567}}}}}}]}}"#
        );
        let (code, result) = http_post(port, "/api/edit", &txn);
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "{result}");
        assert!(result.contains(r#""applied""#), "{result}");

        // Scoped so the guard is really released before the next request:
        // shadowing it with `cache.as_ref()` and then calling `drop` on the
        // *reference* leaves the mutex held, and the `/api/slide` call below
        // deadlocks against it. (The compiler's `dropping_references` lint
        // caught exactly that here; the block is the fix, not a `let _`.)
        {
            let guard = RENDER_CACHE.lock().expect("cache lock");
            let cache = guard.as_ref().expect("a cache after an edit");
            assert_ne!(
                cache.generation, generation_before,
                "the edit must bump the generation"
            );
            assert!(
                cache.entries.is_empty(),
                "every pre-edit render must have been dropped"
            );
        }

        // And the served picture must actually differ afterwards.
        let (code, after) = http_call(port, "GET", "/api/slide?n=0&scale=1");
        assert_eq!(code, 200);
        assert_ne!(
            before, after,
            "moving a shape must change the rendered slide"
        );
    }

    /// A refused transaction changes nothing -- neither the document nor the
    /// cache. DM-REQ-18's rollback is the engine's; keeping the cache is
    /// this crate's half of it, and throwing away still-correct renders on a
    /// no-op would be a (harmless but real) lie about what happened.
    #[test]
    fn a_refused_transaction_leaves_the_render_cache_alone() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");
        let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=1");
        assert_eq!(code, 200);
        let generation_before = RENDER_CACHE
            .lock()
            .expect("cache lock")
            .as_ref()
            .map(|c| c.generation)
            .expect("a cache after a render");

        // A target that parses but resolves to nothing: E_MUTATION_REJECTED.
        let txn = r#"{"ops":[{"set_shape_transform":{"target":"00000000000000000000000000000000","flip_h":true}}]}"#;
        let (code, body) = http_post(port, "/api/edit", txn);
        let text = String::from_utf8_lossy(&body).into_owned();
        assert_eq!(code, 400, "{text}");
        assert!(text.contains(r#""error_version""#), "{text}");

        {
            let guard = RENDER_CACHE.lock().expect("cache lock");
            let cache = guard.as_ref().expect("a cache");
            assert_eq!(
                cache.generation, generation_before,
                "a refusal must not bump the generation"
            );
            assert!(
                !cache.entries.is_empty(),
                "a refusal must not throw away correct renders"
            );
        }
    }

    /// Save is one serialize, staged: `/api/save` reports the engine's own
    /// loss summary and `/api/save/bytes` hands back the very bytes that
    /// summary describes.
    #[test]
    fn save_stages_one_serialize_and_serves_exactly_those_bytes() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");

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
        assert_eq!(bytes.len(), declared, "the download must be what was staged");
        assert_eq!(&bytes[..2], b"PK", "a .pptx is a zip");
    }

    /// `/api/save/to` never overwrites, and says so with the path named.
    #[test]
    fn saving_to_an_existing_path_is_refused_rather_than_overwriting() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");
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

    /// [`http_call`], but returning the response *head* -- the only place a
    /// `Content-Disposition` can be checked.
    fn http_call_head(port: u16, target: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            .expect("connect to the test server");
        let request =
            format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).expect("write request");
        stream.flush().expect("flush request");
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).expect("read response");
        let sep = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a response with a header terminator");
        let head = String::from_utf8_lossy(&buf[..sep]).into_owned();
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("a status code");
        (status, head)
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
        open_deck(&corpus("three-slides.pptx").to_string_lossy())
            .expect("the smoke fixture must open");
        let (code, _) = http_post(port, "/api/save", "");
        assert_eq!(code, 200);

        // A German umlaut and a CJK character, plus a CRLF injection attempt.
        let requested = "Pr\u{e4}sentation \u{767a}\u{8868}\r\nX-Injected: yes.pptx";
        let (code, head) = http_call_head(
            port,
            &format!("/api/save/bytes?name={}", percent_encode_for_test(requested)),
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

    /// Percent-encode a query value the way the page's `encodeURIComponent`
    /// does, for the tests above. Deliberately conservative -- it encodes
    /// everything that is not unreserved, which is always valid even where
    /// it is not required.
    fn percent_encode_for_test(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() * 3);
        for byte in raw.as_bytes() {
            let c = *byte as char;
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                out.push(c);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    /// **The regression test for a stale cache that no op could expose
    /// until `add_slide` existed.** `/api/deck` must report the slide count
    /// the engine holds NOW, not the one it held when the deck was opened.
    #[test]
    fn deck_state_tracks_the_slide_count_after_a_structural_edit() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy())
            .expect("the smoke fixture must open");

        let (_, before) = http_call(port, "GET", "/api/deck");
        assert!(
            String::from_utf8_lossy(&before).contains(r#""slide_count":1"#),
            "the fixture opens with one slide"
        );

        let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "{result}");
        assert!(result.contains(r#""slide":1"#), "the new slide's index: {result}");

        let (_, after) = http_call(port, "GET", "/api/deck");
        let after = String::from_utf8_lossy(&after).into_owned();
        assert!(
            after.contains(r#""slide_count":2"#),
            "the page must be told the deck grew, not a count cached at open: {after}"
        );
    }

    /// **The server, not the page, knows whether the deck has unsaved
    /// edits.** Found the hard way: the browser tab was closed with edits
    /// applied and opened again; the document was intact (it lives in this
    /// process) but the fresh page believed nothing had changed, so the
    /// mark on Save was gone and "go home" would have discarded the edits
    /// without asking. `/api/deck` now carries `edited`, and the page takes
    /// its `dirty` from that when it loads.
    ///
    /// A second GET stands in for the reopened page: it is a request with
    /// no memory of the first, and it is still told `true`.
    #[test]
    fn deck_state_says_whether_the_deck_has_edits_and_a_reloaded_page_is_still_told() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy())
            .expect("the smoke fixture must open");
        let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();

        assert!(state().contains(r#""edited":false"#), "just opened: {}", state());

        let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
        assert!(state().contains(r#""edited":true"#), "{}", state());
        assert!(state().contains(r#""edited":true"#), "and again, to a page that was not there: {}", state());

        // A refused transaction changes nothing, including this.
        let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"no_such_op":{}}]}"#);
        assert_ne!(code, 200);
        assert!(state().contains(r#""edited":true"#), "{}", state());

        // Discarding everything puts the deck back as opened.
        let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"reset_all":{}}]}"#);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
        assert!(state().contains(r#""edited":false"#), "{}", state());

        // The page reads it where it reads everything else about the deck.
        assert!(UI_HTML.contains("dirty = !!state.edited;"));
        assert!(UI_HTML.contains(r#"$("saveTop").classList.toggle("dirty", dirty);"#));
    }

    /// **Spelling and grammar lines live in the editor and nowhere else.**
    /// Asked for: red under a spelling mistake, blue under a grammar one,
    /// a click for the fix -- and "all of the spell check lines should also
    /// not be seen in present mode if the user does not want to make the
    /// suggested fixes". The check reports boxes; it changes neither the
    /// document, nor the picture of it that the slide show is made of.
    #[test]
    fn proofreading_reports_boxes_and_leaves_slide_show_and_document_alone() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
        let (code, made) = http_post(
            port,
            "/api/edit",
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":500000,"y":500000},"ext_emu":{"cx":6000000,"cy":900000},"text":"He don't like teh rings"}}]}"#,
        );
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&made));
        let get = |path: &str| http_call(port, "GET", path).1;
        let picture = get("/api/slide?n=0&scale=1");
        let saved = || http_post(port, "/api/save", "").1;
        let document = saved();

        let found = String::from_utf8_lossy(&get("/api/proof?n=0")).into_owned();
        assert!(found.contains(r#""kind":"grammar""#) && found.contains(r#""fixes":["doesn't"]"#), "{found}");
        assert!(found.contains(r#""kind":"spelling","message":"Spelling","was":"teh""#), "{found}");
        assert!(found.contains(r#""boxes":[{"x":"#), "placed on the slide: {found}");
        let (code, fixes) = http_post(port, "/api/proof/suggest", "teh");
        assert_eq!(code, 200);
        assert!(String::from_utf8_lossy(&fixes).starts_with(r#"{"fixes":["the""#));

        assert_eq!(get("/api/slide?n=0&scale=1"), picture, "no line is in the slide's picture");
        assert_eq!(saved(), document, "and none is in the document");

        // The page: presenting takes the layer and the typing marks away.
        let part = |start: &str| {
            let rest = UI_HTML.split(start).nth(1).expect("the function");
            rest.split("\n}\n").next().expect("its body").to_string()
        };
        let enter = part("async function enterPresent() {");
        assert!(enter.contains("paintProof();") && enter.contains("clearTypedProof();"));
        let paint = part("function paintProof() {");
        assert!(paint.contains("layer.hidden = presenting;"));
        assert!(paint.contains("if (presenting || slideCx <= 0 || slideCy <= 0) { layer.replaceChildren(); return; }"));
        assert!(part("async function exitPresent() {").contains("paintProof();"));
        let show = UI_HTML.split(r#"<div id="present" hidden>"#).nth(1).expect("the slide show");
        let show = show.split("</section>").next().unwrap_or("");
        assert!(!show.contains(r#"id="proofLayer""#), "the layer is not inside the slide show");
        // A fix goes through the text ops, so formatting is kept.
        assert!(part("async function fixOnSlide(issue, to) {").contains("lineOps(issue.id, para, was,"));
    }

    /// `/api/new` opens a real, editable deck from the compiled-in template.
    ///
    /// Asserting it returns 200 would prove nothing; this asserts the
    /// session that results is a document the engine can render and edit —
    /// which is the whole claim the start screen's "Create a presentation"
    /// button makes.
    #[test]
    fn new_deck_opens_a_blank_editable_presentation() {
        let _guard = lock_globals();
        let port = start_test_server();

        let (code, body) = http_post(port, "/api/new", "");
        let state = String::from_utf8_lossy(&body).into_owned();
        assert_eq!(code, 200, "{state}");
        assert!(state.contains(r#""open":true"#), "{state}");
        assert!(state.contains(r#""slide_count":1"#), "one blank slide: {state}");
        assert!(
            state.contains(UNSAVED_PATH),
            "a deck with no file must say so rather than invent a path: {state}"
        );
        // 16:9, so a new deck does not open at some surprising shape.
        assert!(state.contains(r#""slide_cx_emu":12192000"#), "{state}");
        assert!(state.contains(r#""slide_cy_emu":6858000"#), "{state}");

        // It renders.
        let (code, png) = http_call(port, "GET", "/api/slide?n=0&scale=1");
        assert_eq!(code, 200);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "real PNG bytes");

        // It is empty, and it is editable: a shape added to it resolves.
        let (_, slide) = http_call(
            port,
            "GET",
            &format!(
                "/api/model?q={}",
                percent_encode_for_test(r#"{"kind":"slide","index":0}"#)
            ),
        );
        let slide = String::from_utf8_lossy(&slide).into_owned();
        assert!(slide.contains(r#""shapes":[]"#), "a blank slide: {slide}");

        let (code, result) = http_post(
            port,
            "/api/edit",
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":0,"y":0},"ext_emu":{"cx":100,"cy":100},"text":"hi"}}]}"#,
        );
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "a new deck must be editable: {result}");
    }

    /// **The template's layout can take a title**, which is the one
    /// property that made `one-title.pptx`-minus-its-title the right
    /// starting point and `minimal.pptx` the wrong one: `minimal`'s layout
    /// carries no placeholders at all, so `add_title` would refuse on every
    /// deck a user created here.
    #[test]
    fn a_new_deck_can_take_a_title() {
        let _guard = lock_globals();
        let port = start_test_server();
        let (code, _) = http_post(port, "/api/new", "");
        assert_eq!(code, 200);

        let (code, result) = http_post(
            port,
            "/api/edit",
            r#"{"ops":[{"add_title":{"slide":0,"text":"First slide"}}]}"#,
        );
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "a new deck's layout must support a title: {result}");
        assert!(result.contains(r#""created""#), "{result}");
    }

    /// Closing really closes: the deck is gone from the server, not just
    /// hidden by the page.
    ///
    /// This is the half that makes the start screen honest. If `/api/close`
    /// only told the page to show the start screen, a reload would bring
    /// the old deck straight back and `/api/slide` would keep serving its
    /// pixels to anything that asked.
    #[test]
    fn closing_drops_the_session_on_the_server() {
        let _guard = lock_globals();
        let port = start_test_server();
        let (code, _) = http_post(port, "/api/new", "");
        assert_eq!(code, 200);

        let (code, body) = http_post(port, "/api/close", "");
        let state = String::from_utf8_lossy(&body).into_owned();
        assert_eq!(code, 200, "{state}");
        assert!(state.contains(r#""open":false"#), "{state}");

        // The page would learn the same thing on a reload.
        let (_, body) = http_call(port, "GET", "/api/deck");
        let state = String::from_utf8_lossy(&body).into_owned();
        assert!(
            state.contains(r#""open":false"#),
            "a reload must not resurrect the closed deck: {state}"
        );

        // And the pixels are gone with it.
        let (code, _) = http_call(port, "GET", "/api/slide?n=0&scale=1");
        assert_ne!(code, 200, "a closed deck must not still serve renders");
    }

    /// There is a way back to the start screen from an open deck.
    ///
    /// Without one, "create a presentation" is reachable only in a process
    /// that was launched with no file and has not opened one yet -- so
    /// anyone who ran `xenon-viewer deck.pptx` could never reach it at all.
    #[test]
    fn an_open_deck_can_return_to_the_start_screen() {
        assert!(UI_HTML.contains(r#"id="homeBtn""#), "a way back to the start screen");
        assert!(UI_HTML.contains("/api/close"), "it must really close the deck");
        // Closing discards unsaved edits, so it must not be a single
        // unguarded click when there are any.
        let home = UI_HTML.split("async function goHome() {").nth(1).expect("goHome");
        let home = home.split("\n}\n").next().expect("its body");
        assert!(
            home.find("okToLeave()").expect("returning home asks first")
                < home.find("/api/close").expect("and then closes"),
            "returning home with unsaved edits must ask first"
        );
    }

    /// **Xenon asks its own questions.** An embedded browser may switch
    /// `confirm()` off and answer "no" for the person: the Xenon button
    /// then did nothing at all whenever there were unsaved edits, as did
    /// Delete slide, Discard all changes and Clear list.
    #[test]
    fn no_feature_waits_on_a_browser_dialog() {
        for native in ["confirm(", "alert(", "prompt("] {
            assert!(!UI_HTML.contains(native), "{native} can be switched off by the browser");
        }
        let part = |start: &str| {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("its body").to_string()
        };
        for start in ["async function resetAllAsk() {", "async function clearRecents() {"] {
            assert!(part(start).contains("await askUser({"), "{start} asks in the page");
        }
        // A slide is deleted at once, as in every editor: Undo brings it
        // back, so there is nothing to ask.
        assert!(!part("async function deleteSlide() {").contains("askUser"));
        // Every way out of a deck with unsaved work asks, the picker's too.
        assert!(part("async function openDeck() {").contains("await okToLeave()"));
        // A double click on Xenon must not answer its own question: only
        // the dialog's buttons and Esc do.
        assert!(!UI_HTML.contains(r#"$("askSheet").addEventListener("click""#));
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
            Engine::open(&[Blob { name: "document", bytes: &bytes }], "{}").expect("opens").slide_count()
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
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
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
        assert_eq!(slides_in(&file), 1, "the other program's version is still there");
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
        assert_eq!(http_post(port, "/api/save/to", &fresh.to_string_lossy()).0, 200);
        assert!(state().contains("fresh.pptx"), "{}", state());
        http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
        assert_eq!(http_post(port, "/api/save/here", "").0, 200);
        assert_eq!(slides_in(&fresh), 2);
        // Save a copy still never overwrites unasked.
        assert_eq!(http_post(port, "/api/save", "").0, 200);
        assert_eq!(http_post(port, "/api/save/to", &file.to_string_lossy()).0, 409);
        let _ = std::fs::remove_dir_all(&dir);

        // The page: the key everywhere, typing included, and the question.
        assert!(UI_HTML.contains(r#"if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "s") {"#));
        assert!(UI_HTML.contains(r#"fetch("/api/save/here", { method: "POST", body: replace ? "replace" : "" });"#));
        assert!(UI_HTML.contains(r#"title: "This file was changed somewhere else","#));
        assert!(UI_HTML.contains("if (hasFile) return saveHere();"), "leaving asks to Save, not only Save a copy");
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
        assert!(recents.contains("Solar tour.pptx") && !recents.contains("talk.pptx"), "{recents}");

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

    /// **Shapes line up while they are dragged.** A moving shape's edges
    /// and middle are held to the slide's edges and middle and to every
    /// other shape's, within a few pixels; thin lines show what it lined up
    /// with while it is held, and go when it is let go. Alt moves freely.
    #[test]
    fn shapes_line_up_while_they_are_dragged() {
        for needle in [
            r#"<div id="guides" aria-hidden="true"></div>"#,
            "const GUIDE_SNAP_PX = 6;",
            "  if (!d.mode) snapMove(d);
  paintDrag();",
            "  if (d.alt || slideCx <= 0 || slideCy <= 0) return;",
            "const out = [{ at: 0, by: null }, { at: size / 2, by: null }, { at: size, by: null }];",
            "d.dx += nearestLineUp(before, xs, \"x\", reachX);",
            "  paintFrame();
  paintGuides(d.guides);
}",
            "  if (!d) return;
  paintGuides(null);
  endTurning();",
            "  drag = null;
  paintGuides(null);
  endTurning();",
            "<td>Drag a shape</td>",
        ] {
            assert!(UI_HTML.contains(needle), "missing: {needle}");
        }
    }

    /// **A slide is dragged to its place in the strip.** Pressing on a
    /// slide and moving picks it up; letting go moves it there with one
    /// `reorder_slide`, which Ctrl+Z undoes. The strip's pictures move with
    /// their slides instead of all being drawn again.
    #[test]
    fn a_slide_is_dragged_to_its_place_in_the_strip() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("open");
        // Each slide, by its id.
        let title = |n: usize| {
            let q = format!(r#"{{"kind":"slide","index":{n}}}"#);
            let body = http_call(port, "GET", &format!("/api/model?q={}", percent_encode_for_test(&q))).1;
            let v = String::from_utf8_lossy(&body).into_owned();
            v.split(r#""object_id":"#).nth(1).and_then(|s| s.split(',').next()).unwrap_or("").to_owned()
        };
        let before: Vec<String> = (0..3).map(title).collect();
        assert!(!before[0].is_empty(), "{:?}", before);
        assert!(before[0] != before[1] && before[1] != before[2] && before[0] != before[2], "three different slides");
        // What the page sends on a drop of slide 1 after slide 3.
        let (code, body) = http_post(port, "/api/edit", r#"{"ops":[{"reorder_slide":{"slide":0,"to":2}}]}"#);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
        let after: Vec<String> = (0..3).map(title).collect();
        assert_eq!(after, vec![before[1].clone(), before[2].clone(), before[0].clone()]);
        assert_eq!(http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#).0, 200);
        assert_eq!((0..3).map(title).collect::<Vec<_>>(), before, "undo puts it back");

        // The page: a press that moves picks the slide up; the drop is
        // where the line was; a reorder moves the pictures.
        for needle in [
            r#"<div id="stripDrop" hidden></div>"#,
            r#"$("strip").addEventListener("pointerdown", (e) => {"#,
            "if (Math.hypot(d.x - d.x0, d.y - d.y0) < STRIP_DRAG_START_PX) return;",
            "const to = stripTargetFor(stripGapAt(d.y), d.from);",
            "return gap > from ? gap - 1 : gap;",
            "if (moved) permuteThumbs(moved.from, moved.to);",
            r#"const done = await postEdit({ ops: [{ reorder_slide: { slide: from, to } }] }, "reorder_slide");"#,
            "<td>Drag a slide</td>",
        ] {
            assert!(UI_HTML.contains(needle), "missing: {needle}");
        }
        assert!(!UI_HTML.contains(r#"draggable="true""#), "pointer events, not the browser's drag and drop");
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
        assert_eq!(std::fs::read(&kept[0]).unwrap(), original, "the backup is the file as it was");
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
        assert!(state().contains("other.pptx") && state().contains(r#""saved":true"#), "{}", state());
        http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#);
        assert_eq!(http_post(port, "/api/save/here", "").0, 200);
        let n = |p: &std::path::Path| {
            let b = std::fs::read(p).unwrap();
            Engine::open(&[Blob { name: "document", bytes: &b }], "{}").unwrap().slide_count()
        };
        assert_eq!(n(&other), 4);
        assert_eq!(n(&file), 3, "the first file keeps what it was last saved with");
        assert_eq!(backups().len(), 2, "one backup per file per session");
        drop(data);
        let _ = std::fs::remove_dir_all(&dir);

        // The page: every applied edit schedules a save; the note says so.
        assert!(UI_HTML.contains("  paintHistory();\n  scheduleAutosave();\n}"));
        assert!(UI_HTML.contains("const AUTOSAVE_AFTER_MS = 2000;"));
        assert!(UI_HTML.contains(r#"<button id="saveState" type="button" hidden></button>"#));
        assert!(UI_HTML.contains(r#"saved: ["Saved", "check", why || "All changes saved"],"#));
        assert!(UI_HTML.contains(r#"res = await fetch("/api/save/to?replace=1", { method: "POST", body: target });"#));
        assert!(UI_HTML.contains("if ((await saveHereGuarded(false, true)) === \"saved\") return true;"), "leaving saves first");
    }

    /// **A picture from this computer goes on the slide.** Insert > Image
    /// opens the file chooser and a picture file dropped on the editor is
    /// placed where it lands; either way the page sends one `add_picture`
    /// at the picture's own size (made to fit), and the engine takes it
    /// through the server and reports the new picture.
    #[test]
    fn a_picture_from_this_computer_goes_on_the_slide() {
        assert!(UI_HTML.contains(r#"<button id="insImage" type="button" title="A picture from this computer">"#));
        assert!(UI_HTML.contains(r#"<input id="imgFile" type="file" hidden accept="image/*">"#));
        assert!(UI_HTML.contains("insertImageFile(file, slideFraction(e));"), "a drop lands where it is let go");
        assert!(UI_HTML.contains("let w = pic.width * 9525;"), "its own size, 96 to the inch");
        assert!(UI_HTML.contains("const k = Math.min(1, (slideCx * 0.8) / w, (slideCy * 0.8) / h);"), "made to fit");
        assert!(UI_HTML.contains(r#"const KEPT_IMAGE_TYPES = { "image/png": "png", "image/jpeg": "jpeg", "image/gif": "gif" };"#));
        assert!(UI_HTML.contains("if (v.getUint16(entry, little) === 0x0112) {"), "a sideways phone photo is found");
        assert!(UI_HTML.contains("rot_60kdeg: turn.rot * 60000, flip_h: !!turn.flipH, flip_v: !!turn.flipV,"), "and turned upright by its frame");
        assert!(UI_HTML.contains("Xenon can add PNG, JPEG and GIF pictures"), "other kinds are turned away, saying why");

        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
        // A 1 x 1 PNG.
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
        let (code, result) = http_post(
            port,
            "/api/edit",
            &format!(r#"{{"ops":[{{"add_picture":{{"slide":0,"off_emu":{{"x":100,"y":100}},"ext_emu":{{"cx":952500,"cy":952500}},"format":"png","image_base64":"{png}"}}}}]}}"#),
        );
        let result = String::from_utf8_lossy(&result).into_owned();
        assert_eq!(code, 200, "{result}");
        assert!(result.contains(r#""op":"add_picture""#) && result.contains(r#""created":""#), "{result}");
        let id = result.split(r#""created":""#).nth(1).and_then(|r| r.split('"').next()).expect("the id");
        let q = format!(r#"{{"kind":"shape","object_id":"{id}"}}"#);
        let (code, view) = http_call(port, "GET", &format!("/api/model?q={}", percent_encode_for_test(&q)));
        let view = String::from_utf8_lossy(&view).into_owned();
        assert_eq!(code, 200, "{view}");
        assert!(view.contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#), "a picture: {view}");
    }

    /// **Undo and redo.** The engine keeps the versions; the server says
    /// whether there is a step either way, and that the deck is no longer
    /// edited once every step is undone; the page offers the two buttons,
    /// the Edit menu entries and Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z, and sends
    /// a burst of typing (or one action made of several transactions) as
    /// one step.
    #[test]
    fn undo_and_redo_step_through_the_changes() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
        let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();
        assert!(state().contains(r#""can_undo":false,"can_redo":false"#), "{}", state());

        let add = r#"{"ops":[{"add_slide":{}}],"undo_group":"g1"}"#;
        for _ in 0..2 {
            let (code, result) = http_post(port, "/api/edit", add);
            assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
        }
        assert!(state().contains(r#""slide_count":3"#), "{}", state());
        assert!(state().contains(r#""edited":true"#));
        assert!(state().contains(r#""can_undo":true,"can_redo":false"#), "{}", state());

        let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
        // One group, one step: both slides went.
        assert!(state().contains(r#""slide_count":1"#), "{}", state());
        assert!(state().contains(r#""edited":false"#), "every step undone: {}", state());
        assert!(state().contains(r#""can_undo":false,"can_redo":true"#), "{}", state());
        let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#);
        assert_eq!(code, 400, "nothing left to undo");

        let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"redo":{}}]}"#);
        assert_eq!(code, 200);
        assert!(state().contains(r#""slide_count":3"#), "{}", state());
        assert!(state().contains(r#""edited":true"#));

        // The page: two buttons on the bar, the Edit menu, the keys.
        assert!(UI_HTML.contains(r#"<button id="fbUndo" class="fb" type="button" disabled title="Undo (Ctrl+Z)">Undo</button>"#));
        assert!(UI_HTML.contains(r#"<button id="fbRedo" class="fb" type="button" disabled title="Redo (Ctrl+Y)">Redo</button>"#));
        assert!(UI_HTML.contains(r#"{ label: "Undo", ic: "undo", hint: "Ctrl+Z", run: () => stepHistory(true) },"#));
        assert!(UI_HTML.contains(r#"if (key === "z" || key === "y") {"#));
        assert!(UI_HTML.contains(r#"stepHistory(key === "z" && !e.shiftKey);"#));
        assert!(UI_HTML.contains(r#"data-i="redo""#), "redo has an icon");
        // What makes one step of several transactions.
        assert!(UI_HTML.contains(r#"return g ? { ...txn, undo_group: g } : txn;"#));
        assert!(UI_HTML.contains(r#"group: (opts && opts.group) || stepGroup || newGroup("typing"),"#));
        assert!(UI_HTML.contains(r#"if (!(await sendTxn(ops, "set_run_text", t.group))) return;"#));
        for action in ["drawEndNow(e)", "buildShapesNow(specs, label, asOne)", "duplicateIdsNow(ids, steps)", "asOneStep(pasteClipNow)"] {
            assert!(UI_HTML.contains(action), "{action} runs as one step");
        }
        // A shape goes at the first press of Delete.
        assert!(!UI_HTML.contains("Click again to delete"));
    }

    /// **Double-click a picture and pull its sides in to crop it.** The
    /// page's half: a double-click, Enter and the Crop button all lead to
    /// the crop view; what it writes is the frame and the crop in ONE
    /// transaction; Esc puts it back. The engine's half: the op the page
    /// sends is accepted for a real picture, and the whole image is asked
    /// for at the route the page uses.
    #[test]
    fn a_picture_is_cropped_by_pulling_its_sides_in() {
        assert!(UI_HTML.contains(r#"if (now && now.kind === "pic") startCrop(id);"#), "double-click");
        assert!(UI_HTML.contains("startCrop(selectedId);"), "Enter and the Crop button");
        assert!(UI_HTML.contains(r#"const ops = [reshapeOp(box), { set_picture_crop: { target: it.id, ...crop } }];"#));
        assert!(UI_HTML.contains("else finishCrop(false);"), "Esc puts it back");
        assert!(UI_HTML.contains("/api/picture/whole?id="));
        // The crop view is editor chrome: it sits in the overlay, never in
        // the slide's own picture.
        assert!(UI_HTML.contains("boxes.push(frameLayer(), cropLayer());"));
        // Only a picture on the slide itself, not a piece of a group.
        assert!(UI_HTML.contains(r#"if (!s || s.kind !== "pic" || s.depth !== 0) return;"#));

        let deck = include_bytes!("../../../corpus/00_smoke/anim-media.pptx");
        let blobs = [Blob {
            name: "document",
            bytes: deck,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
        let slide = engine.model_view(r#"{"kind":"slide","index":0}"#).expect("the slide view");
        let id = slide
            .split(r#""shapes":[{"object_id":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the picture")
            .to_string();
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("the shape view");
        assert!(view.contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#), "{view}");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":700000,"y":500000}},"ext_emu":{{"cx":1800000,"cy":1500000}},"rot_60kdeg":0,"flip_h":false,"flip_v":false}}}},{{"set_picture_crop":{{"target":"{id}","l":10000,"t":0,"r":0,"b":0}}}}]}}"#
            ))
            .expect("cropped");
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("the shape view");
        assert!(view.contains(r#""crop":{"l":10000,"t":0,"r":0,"b":0}"#), "{view}");
        // This deck's picture is a video's poster frame with no image the
        // engine can decode: the route says so rather than inventing one.
        assert_eq!(engine.picture_source_png(&id, 1600).expect("a picture"), None);
    }

    /// **Every corner and side resizes, and a circle turns, holding at 0,
    /// 45, 90...** A picture has those in place of the Arrange button,
    /// whose other choices are still under Shape.
    #[test]
    fn a_picture_has_eight_handles_and_a_circle_to_turn_it() {
        assert!(UI_HTML.contains(
            "const HANDLE_AT = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];"
        ));
        assert!(UI_HTML.contains("const SNAP_EVERY = 45, SNAP_WITHIN = 6;"));
        let part = |start: &str| {
            let rest = UI_HTML.split(start).nth(1).expect("the function");
            rest.split("\n}\n").next().expect("its body")
        };
        assert!(part("function turnedBox(it, d) {").contains("deg = wholeTurn(held)"));
        assert!(part("function syncBar() {")
            .contains(r#"$("fbArrange").hidden = picked.size === 1 && !!picked1 && picked1.kind === "pic";"#));
        for kept in ["zFront", "zBack", "flipH", "flipV"] {
            assert!(UI_HTML.contains(&format!(r#"<button id="{kept}""#)), "{kept} is still under Shape");
        }
        // The slide keeps its size when a handle reaches past its edge.
        let stage = UI_HTML.split("  #stage {").nth(1).expect("the stage");
        assert!(stage.split('}').next().expect("its rule").contains("overflow: clip;"));

        // What a handle writes: box, angle and mirroring in the one op.
        let deck = include_bytes!("../../../corpus/00_smoke/anim-media.pptx");
        let blobs = [Blob {
            name: "document",
            bytes: deck,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
        let slide = engine.model_view(r#"{"kind":"slide","index":0}"#).expect("the slide view");
        let id = slide
            .split(r#""shapes":[{"object_id":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the picture")
            .to_string();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":250000,"y":350000}},"ext_emu":{{"cx":2000000,"cy":1500000}},"rot_60kdeg":2700000,"flip_h":false,"flip_v":false}}}}]}}"#
            ))
            .expect("the picture turns");
        let view = engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("the shape view");
        assert!(view.contains(r#""rot_60kdeg":2700000"#), "{view}");

        // That it shows, on something that can be seen (that picture is blank).
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let made = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":1000000,"y":1000000},"ext_emu":{"cx":4000000,"cy":1500000},"text":""}}]}"#,
            )
            .expect("a rectangle");
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("its id")
            .to_string();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"C00000"}}}}}}]}}"#
            ))
            .expect("a fill to see it by");
        let square = engine.render_png(0, r#"{"scale":0.25}"#).expect("a render");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","rot_60kdeg":2700000}}}}]}}"#
            ))
            .expect("it turns");
        assert!(engine.render_png(0, r#"{"scale":0.25}"#).expect("a render") != square, "and it shows");
    }

    /// **Nothing lies on the Xenon button.** A tall menu scrolls in the
    /// room under what opened it, and an open window passes the press on.
    #[test]
    fn the_xenon_button_works_the_first_time() {
        let place = UI_HTML.split("function placePop(").nth(1).expect("placePop");
        let place = place.split("
}
").next().expect("its body");
        assert!(place.contains("const below = full <= under || under >= over;"));
        assert!(UI_HTML.contains(r#"e.target.classList.contains("modal")"#));
    }

    /// **Saved work can be left without a question, and only saved work.**
    /// `saved` is the document as it is now being in a file: a later edit,
    /// or an edit between staging and writing, takes it back.
    #[test]
    fn saved_means_the_document_as_it_is_now_is_in_a_file() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
        let says = |flag: &str| String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).contains(flag);
        let edit = || http_post(port, "/api/edit", r#"{"ops":[{"add_slide":{}}]}"#).0;
        let stage = || http_post(port, "/api/save", "").0;
        let write = |name: &str| {
            let path = std::env::temp_dir().join(format!("xenon-saved-{}-{port}-{name}.pptx", std::process::id()));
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
        assert!(says(r#""saved":false"#), "what was written is the older document");
    }

    /// The page and the server must agree on the never-saved sentinel.
    ///
    /// The page compares `path` against its own copy to decide whether a
    /// save has a file to sit beside; if the two drifted, a new deck would
    /// silently fall into the "derive a name from the path" branch and
    /// propose `(new presentation)-edited.pptx` again — a relative,
    /// nonsense destination. Cheap to pin, invisible when wrong.
    #[test]
    fn the_page_and_the_server_agree_on_the_unsaved_sentinel() {
        assert!(
            UI_HTML.contains(&format!(r#"const UNSAVED_PATH = "{UNSAVED_PATH}";"#)),
            "ui.html must declare the same sentinel as main.rs ({UNSAVED_PATH:?})"
        );
    }

    /// The start screen exists, offers both routes, and is what a deckless
    /// viewer shows.
    #[test]
    fn the_start_screen_offers_both_ways_in() {
        assert!(UI_HTML.contains(r#"id="start""#), "a start screen");
        assert!(UI_HTML.contains(r#"id="startOpen""#), "an open-a-deck choice");
        assert!(UI_HTML.contains(r#"id="startNew""#), "a create-a-deck choice");
        assert!(UI_HTML.contains("/api/new"), "the create choice must call the endpoint");
        // The create path must land in the editor, not just open a deck.
        // The editor is the bar above the slide, which every open deck
        // has; a new one is pointed at it rather than at a side panel.
        let new_deck = UI_HTML.split("async function newDeck()").nth(1).expect("newDeck");
        let new_deck = new_deck.split("async function goHome()").next().expect("its body");
        assert!(new_deck.contains("applyDeck(data)"), "a new deck is applied like any other");
        assert!(new_deck.contains("Text box"), "and the user is told where to start");
        assert!(UI_HTML.contains(r#"id="fmtBar""#), "the bar it points at exists");
    }

    // ------------------------------------------------------------------
    // Recent presentations and the home page.
    // ------------------------------------------------------------------

    /// A private recent-list folder for one test, installed for the whole
    /// test process and removed again on drop. Every test that uses it
    /// holds [`exclusive`] first, so two never share a folder.
    struct RecentDir(PathBuf);

    impl RecentDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "xenon-viewer-recent-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a scratch data folder");
            recent::set_dir(Some(dir.clone()));
            RecentDir(dir)
        }
    }

    impl Drop for RecentDir {
        fn drop(&mut self) {
            recent::set_dir(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn json_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
        let at = json.find(&format!("\"{key}\":\""))? + key.len() + 4;
        json[at..].split('"').next()
    }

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
        assert!(listed.contains(r#""slides":3,"exists":true,"thumb":false"#), "{listed}");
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
        assert_eq!(kept, small, "the picture is the engine's render, byte for byte");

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
        assert_eq!(code, 404, "an edited session's render is not the file's picture");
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
        assert!(listed.contains(r#""slides":1,"exists":true,"thumb":true"#), "{listed}");
    }

    /// A file the engine was never going to read is refused in words a
    /// person can act on, before anything is read -- and a Google Slides
    /// shortcut gets the sentence that says what it actually is.
    #[test]
    fn files_that_are_not_presentationml_are_refused_in_plain_words() {
        let gslides = unsupported_reason("Quarterly review.gslides").expect("a reason");
        assert!(gslides.contains("Google Slides") && gslides.contains("paste the link"), "{gslides}");
        assert!(unsupported_reason("OLD.PPT").expect("a reason").contains("before 2007"));
        assert!(unsupported_reason("talk.odp").is_some());
        assert!(unsupported_reason("talk.key").is_some());
        for fine in ["deck.pptx", "deck.pptm", "show.ppsx", "template.potx", "notes.txt", "noextension"] {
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
        assert!(!others.contains("notes.txt") && !others.contains("real.pptx"), "{text}");
        let decks = text.split(r#""decks":["#).nth(1).expect("decks");
        assert!(decks.split(r#""others""#).next().expect("decks").contains("real.pptx"));
    }

    /// The home page is what the user asked for, held to the page: two
    /// buttons, the recent list wired to its endpoints, and the Google
    /// Slides route explained without naming an off-machine address.
    #[test]
    fn the_home_page_has_two_ways_in_and_the_recent_list() {
        for needed in [
            r#"id="startOpen""#,
            r#"id="startNew""#,
            r#"id="recentGrid""#,
            r#"id="recentClear""#,
            "/api/recent",
            "/api/recent/thumb?key=",
            "/api/recent/remove",
            "/api/recent/clear",
            "Google Slides",
            r#"id="gLink""#,
        ] {
            assert!(UI_HTML.contains(needed), "the home page needs {needed}");
        }
        // The typed-path row moved into the picker; nothing may still reach
        // for the old controls.
        assert!(!UI_HTML.contains("startPath") && !UI_HTML.contains("startGo"));
        // Clearing forgets a list, not files, and asks first.
        assert!(UI_HTML.contains("function clearRecents") && UI_HTML.contains("Only the list is cleared"));
    }

    /// **The one place the page sends the browser off this machine.**
    /// Opening from a Google Slides link hands the browser one address in a
    /// new tab. These pins keep that exit single and narrow: the secure
    /// scheme, Google's documents host and nothing else, an address rebuilt
    /// from the presentation's id rather than passed through, a tab that
    /// cannot reach back -- and no second way out anywhere in the page.
    #[test]
    fn the_google_slides_link_is_the_pages_only_way_off_this_machine() {
        for needed in [
            r#"id="gLink""#,
            r#"id="gOpen""#,
            r#"id="gCancel""#,
            r#"u.protocol !== "https:""#,
            r#"u.hostname !== "docs.google.com""#,
            "/export/pptx",
            r#"link.rel = "noopener noreferrer""#,
        ] {
            assert!(UI_HTML.contains(needed), "the Google Slides flow needs {needed}");
        }
        // One new tab, opened one way, from one function.
        assert_eq!(UI_HTML.matches(r#".target = "_blank""#).count(), 1);
        let open = UI_HTML.split("async function openFromGoogle()").nth(1).expect("openFromGoogle");
        let open = open.split("\nfunction ").next().expect("its body");
        assert!(open.contains(r#"link.target = "_blank""#), "the tab is opened by openFromGoogle");
        assert!(open.contains("googleExportLink("), "and only for a link that passed the gate");
        // No other route off the page: no scripted window, no navigation of
        // this page, no frame, no second transport.
        for other in [
            "window.open(",
            "location.assign(",
            "location.replace(",
            "location.href =",
            r#"target="_blank""#,
            "<iframe",
            "sendBeacon",
            "XMLHttpRequest",
            "WebSocket(",
            "EventSource(",
        ] {
            assert!(!UI_HTML.contains(other), "VV-INV-2: the page must not use {other}");
        }
        // Every request the page itself makes goes to this listener: a
        // root-relative `/api/...` path, or the one variable that is built
        // from such a path a few lines above its use.
        for call in UI_HTML.split("fetch(").skip(1) {
            assert!(
                call.starts_with(r#""/api/"#) || call.starts_with("`/api/") || call.starts_with("url"),
                "a fetch that is not to this listener: fetch({}",
                call.chars().take(40).collect::<String>()
            );
        }
        // The shortcut file Drive leaves on disk points at the same flow.
        let why = unsupported_reason("Quarterly.gslides").expect("refused");
        assert!(why.contains("From Google Slides"), "{why}");
    }

    /// The editor's direct-manipulation controls exist and are wired to the
    /// engine's own ops: the "+" under the slide strip adds a slide, and the
    /// draw tools turn a drag on the slide into one `add_shape`.
    #[test]
    fn the_editor_adds_slides_and_draws_shapes_by_hand() {
        for needed in [
            r#"id="stripAdd""#,
            r#"$("stripAdd").addEventListener("click", addSlide)"#,
            r#"id="drawLayer""#,
            r#"id="toolText""#,
            r#"id="toolRect""#,
            r#"id="toolEllipse""#,
            r#"data-draw="textbox""#,
            r#"$("drawLayer").addEventListener("pointerdown", drawStart)"#,
            r#"$("drawLayer").addEventListener("pointerup", drawEnd)"#,
            "function slideFraction",
        ] {
            assert!(UI_HTML.contains(needed), "the editor needs {needed}");
        }
        // The rubber band is an outline in the page, never a drawing of the
        // slide: what appears on the slide afterwards is the engine's render.
        let draw = UI_HTML.split("async function drawEnd").nth(1).expect("drawEnd");
        let draw = draw.split("\nfunction ").next().expect("its body");
        assert!(draw.contains("{ add_shape: op }"), "a drag ends in the engine's add_shape");
    }

    /// The page is text. A raw control byte in it (one NUL sat in the script
    /// for a long time) makes tools treat the file as binary, and the HTML
    /// parser replaces it before the script ever sees it.
    #[test]
    fn the_page_source_holds_no_control_characters() {
        let bad: Vec<usize> = UI_HTML
            .bytes()
            .enumerate()
            .filter(|(_, b)| *b < 0x20 && *b != b'\n')
            .map(|(i, _)| i)
            .collect();
        assert!(bad.is_empty(), "control bytes at offsets {bad:?}");
    }

    /// **The everyday editor: a bar, not a panel.** The format bar shows
    /// the controls for what is selected and every one of them posts an op
    /// the engine already has -- it is a shorter way to say what the panel
    /// says, never a second editor. The draw tools live in it, so the
    /// earlier test's ids still hold.
    #[test]
    fn the_format_bar_offers_the_everyday_controls_through_engine_ops() {
        for needed in [
            r#"id="fmtBar""#,
            r#"id="fgSlide""#,
            r#"id="fgShape""#,
            r#"id="fgText""#,
            r#"id="fbFont""#,
            r#"id="fbSz""#,
            r#"id="fbB""#,
            r#"id="fbI""#,
            r#"id="fbU""#,
            r#"id="fbColor""#,
            r#"id="fbHl""#,
            r#"id="fbFill""#,
            r#"id="fbLine""#,
            r#"id="fbBg""#,
            r#"id="fbList""#,
            r#"id="fbDel""#,
            r#"id="fbAlign""#,
            "function syncBar",
            "async function barTargets",
        ] {
            assert!(UI_HTML.contains(needed), "the format bar needs {needed}");
        }
        // The bar composes ops; it names none the engine lacks. (That every
        // op the page names is real is `the_edit_panel_composes_exactly_
        // the_engines_current_op_set`'s job; this pins that the bar's own
        // verbs are among them.)
        let bar = UI_HTML.split("// --- The format bar ---").nth(1).expect("the bar's script");
        let bar = bar.split("// --- Picking, moving and resizing").next().expect("its end");
        for op in ["set_run_style", "set_run_font", "set_slide_background"] {
            assert!(bar.contains(op), "the bar should post {op}");
        }
        // Everything rarer is a dropdown beside the bar's own controls, and
        // nothing opens one on the user's behalf: only its own button and
        // the "e" key. (A Transition button used to open the Slide dropdown
        // as well. It was a second door into the same room, and was taken
        // out on request: transitions are under Slide.)
        assert!(UI_HTML.contains(r#"id="optSlide""#), "the options are reached from the bar");
        assert_eq!(UI_HTML.matches("openOptions(").count(), 3, "its definition and two callers");
        assert!(!UI_HTML.contains("fbTrans") && !UI_HTML.contains("openTransitionOptions"));
        assert!(UI_HTML.contains("<h2>Transition</h2>"), "transitions are still offered, under Slide");
        assert!(!UI_HTML.contains("if (!editOpen()) toggleEdit();"));
    }

    /// **Typing on the slide is an input, not a renderer** (VV-INV-1). The
    /// field is an editable box laid over the shape. The page builds it
    /// from the engine's own report of the text, with text nodes and
    /// inline styles and never from markup; all that is ever read back
    /// from it is its text, which reaches the document only as ops; a
    /// paste arrives as plain text; and the browser's own formatting
    /// commands are turned away, so a look can only come from the engine.
    /// The picture of the slide, whenever the field is not up, is the
    /// engine's.
    #[test]
    fn typing_on_the_slide_is_a_field_over_the_engines_picture() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        assert_eq!(UI_HTML.matches(r#"<div id="typeBox" contenteditable="true""#).count(), 1);
        assert_eq!(
            UI_HTML.matches("contenteditable").count(),
            1,
            "one editable surface in the page, and it is the typing field"
        );
        assert!(UI_HTML.contains(r#"id="typeLayer""#));
        assert!(!UI_HTML.contains("<textarea id=\"typeBox\""));

        // Built from the report, piece by piece, as text.
        let blocks = body("function typeBlocksFor(model) {");
        assert!(blocks.contains(r#"textNode("span", "", r.text)"#), "a run is a text node in a span");
        assert!(body("function fillTypeBox(model, always) {").contains("replaceChildren(...blocks)"));
        // Read back as text, and nothing else.
        assert!(body("function typeValue() {").contains("typeBlocks().map(blockText)"));
        assert!(body("function blockText(node) {").contains("node.textContent"));
        // The browser's own formatting, a drop and a styled paste are refused.
        for needed in [
            r#"if ((e.inputType || "").startsWith("format") || e.inputType === "insertFromDrop") e.preventDefault();"#,
            r#"$("typeBox").addEventListener("drop", (e) => e.preventDefault());"#,
            r#"e.clipboardData.getData("text/plain")"#,
            r#"document.execCommand("insertText", false, "#,
        ] {
            assert!(UI_HTML.contains(needed), "{needed}");
        }
        assert!(!UI_HTML.contains(r#"getData("text/html")"#), "a paste is never read as markup");

        let ops = UI_HTML.split("function typingOps(").nth(1).expect("typingOps");
        let ops = ops.split("// --- The format bar ---").next().expect("its end");
        for op in ["insert_paragraph", "delete_paragraph", "set_run_text", "delete_run", "insert_run"] {
            assert!(ops.contains(op), "typing should be expressed with {op}");
        }
        // The model is re-read before each commit, and the ops are worked
        // out against it.
        let commit = body("async function commitTyping(t, value) {");
        assert!(commit.contains("await fetchTextModel(t.id)"), "ops are computed against the engine's text");
        assert!(commit.contains("typingOps(t.id, model, value"));
    }

    /// **What is typed keeps its look while it is typed, and typing never
    /// stalls.** Reported in so many words: "while I am ACTIVELY typing in
    /// a text box any sort of edits like color or bullet points get removed
    /// but once I stop typing it reverts back and does this weird freeze
    /// each time". Both had one cause. The field was a plain text box,
    /// which can show no formatting; to let the formatting be seen at all,
    /// every pause had the engine draw the slide again underneath it --
    /// the stall -- and the next keystroke covered it up again.
    ///
    /// Now the field itself is dressed from the engine's report (size,
    /// weight, slant, underline, strikethrough, colour, font, alignment,
    /// bullets); what is typed and what is formatted go to the engine
    /// without a redraw; and the slide is drawn once, when the typing
    /// ends. A new line takes the bullet and the font of the line above.
    #[test]
    fn text_keeps_its_look_while_typed_and_the_slide_is_drawn_once_at_the_end() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        let dress = body("function dressText(el, props, unit, face, decorate) {");
        for needed in [
            "el.style.fontSize",
            "el.style.fontWeight",
            "el.style.fontStyle",
            "el.style.color",
            "el.style.fontFamily",
            r#"lines.push("underline")"#,
            r#"lines.push("line-through")"#,
        ] {
            assert!(dress.contains(needed), "the field shows {needed}");
        }
        let blocks = body("function typeBlocksFor(model) {");
        assert!(blocks.contains("line.style.textAlign"), "alignment");
        assert!(blocks.contains("p.bullet") && blocks.contains("bulletMark(bullet.char)"), "bullets");
        assert!(blocks.contains("r.typeface || face"), "each run in its own font");
        // ...shown in the face the engine's picture will show it in, so the
        // text does not change face when the typing ends. The four families
        // are the engine's own, by name.
        assert!(dress.contains("el.style.fontFamily = previewFace(face);"));
        for (typeface, family) in [
            ("Calibri", xenon_core::fonts::FontFamily::Carlito),
            ("Times New Roman", xenon_core::fonts::FontFamily::Tinos),
            ("Courier New", xenon_core::fonts::FontFamily::Cousine),
            ("Cambria", xenon_core::fonts::FontFamily::Caladea),
            // Not one of the page's own faces, and not one of the engine's.
            ("Georgia", xenon_core::fonts::FontFamily::Carlito),
        ] {
            assert_eq!(xenon_core::fonts::family_for_typeface(typeface), family, "{typeface}");
            let own = UI_HTML.contains(&format!(r#"  "{}": '"#, typeface.to_lowercase()));
            assert_eq!(own, typeface != "Georgia", "{typeface} in OWN_FACES");
        }

        // Typing and formatting reach the engine without the slide being
        // drawn again...
        let commit = body("async function commitTyping(t, value) {");
        assert!(commit.contains(r#"await sendTxn(ops, "set_run_text", t.group)"#));
        let flush = body("function flushSession(t) {");
        for quiet in [commit, flush] {
            for redraw in ["postEdit(", "showSlide(", "refreshAfterEdits("] {
                assert!(!quiet.contains(redraw), "a commit of typing must not {redraw}");
            }
        }
        let edit = body("async function textEdit(ops, label) {");
        assert!(edit.contains("if (!t) return postEdit({ ops }, label);"), "not typing: the usual redraw");
        assert!(edit.contains("await sendTxn(ops, label, t.group)"), "typing: quietly");
        // ...which `sendTxn` really does not do.
        let send = body("async function sendTxn(ops, label, group) {");
        assert!(!send.contains("showSlide(") && !send.contains("loadShapes("));
        // ...and it is drawn once, at the end, before the field goes away.
        let stop = body("async function stopTyping() {");
        assert_eq!(stop.matches("await refreshAfterEdits();").count(), 1);
        let drawn = stop.find("await refreshAfterEdits();").expect("the one redraw");
        let hidden = stop.find(r#"$("typeLayer").hidden = true;"#).expect("the field is taken away");
        assert!(drawn < hidden, "the picture is right before the field stops covering it");

        // A commit and a change of formatting take turns on one session.
        assert!(body("function inSession(t, fn) {").contains("t.queue.then(fn)"));
        for job in ["async function barRuns(", "async function barParas(", "async function barToggle(", "async function barStrike("] {
            assert!(body(job).contains("await textJob(async () => {"), "{job} runs in the session's turn");
        }

        // A new line takes the bullet and the font of the line above it.
        let ops = body("function typingOps(id, model, value, face) {");
        assert!(ops.contains("set_paragraph_bullet: { target: `${id}:p${at}`, bullet }"));
        assert!(ops.contains("set_run_font: { target: `${id}:p${at}:r0`, typeface: font }"));

        // The page reads a bullet and a font in the very words the ops take
        // -- which is the engine's promise, kept here against the engine.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let made = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"one"}}]}"#,
            )
            .expect("a text box");
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the new shape's id")
            .to_string();
        for bullet in [r#"{"char":"-"}"#, r#"{"auto_num":"arabicPeriod"}"#, r#""none""#] {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{id}:p0","bullet":{bullet}}}}}]}}"#
                ))
                .expect("a bullet");
            let text = engine
                .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
                .expect("the text view");
            assert!(text.contains(&format!(r#""bullet":{bullet}"#)), "{bullet}: {text}");
        }
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_font":{{"target":"{id}:p0:r0","typeface":"Georgia"}}}}]}}"#
            ))
            .expect("a font");
        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
            .expect("the text view");
        assert!(text.contains(r#""typeface":"Georgia""#), "{text}");
    }

    /// **With only a caret, formatting is for what is typed next; with a
    /// selection, for the selection; never for the whole box.** Reported:
    /// "when I press bold, or any other one of those editing features they
    /// apply to all of the text in the textbox, it should only be applied
    /// to what's highlighted by the user or if the user presses one of the
    /// buttons, whatever they type next will have that feature applied".
    ///
    /// The change waits in a pending piece at the caret, dressed as the
    /// next letters will look; when the typing is sent, each pending piece
    /// that was typed in gets its formatting as ops on exactly those
    /// characters. And the highlighter, also reported as not working, is
    /// shown: in the field from the engine's report, and on the slide by
    /// the engine's renderer.
    #[test]
    fn with_only_a_caret_formatting_is_for_what_is_typed_next() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        // Every character-formatting entry point asks the caret first, and
        // only formats existing text when there is a selection to format.
        for (entry, first) in [
            ("async function barRuns(op, fieldsFor) {", "if (pendAtCaret(op, fieldsFor)) return;"),
            ("async function barToggle(field) {", r#"if (pendAtCaret("set_run_style", (r) => ({ [field]: !isOn(r) }))) return;"#),
            ("async function barStrike() {", r#"if (pendAtCaret("set_run_strike","#),
        ] {
            let f = body(entry);
            let pend = f.find(first).unwrap_or_else(|| panic!("{entry} asks the caret: {first}"));
            let job = f.find("await textJob(async () => {").expect("then formats the selection");
            assert!(pend < job, "{entry}: the caret is asked before any text is touched");
        }
        let pend = body("function pendAtCaret(op, fieldsFor) {");
        assert!(pend.contains("if (from !== to) return false;"), "a selection is not pending: it is formatted");
        assert!(!pend.contains("await "), "in place before the keyboard goes back to the field");
        // The whole-box fallback is gone from the character path.
        let targets = body("async function barTargets() {");
        assert!(targets.contains("if (to > from) return rangeTargets(t.id, model, from, to);"));

        // What a typed-in pending piece is owed is paid as ops on exactly
        // its characters, after the text itself is in, in the same turn.
        let settle = body("async function settleTyping(t) {");
        let commit = settle.find("await commitTyping(t, value);").expect("the text first");
        let pay = settle.find("await applyPend(t, piece);").expect("then the formatting");
        assert!(commit < pay);
        assert!(settle.contains("const owed = pendRanges(t);"));
        // Whatever is about to rebuild the field from the engine's text
        // settles first, or a typed-in pending piece would lose its look.
        assert!(body("function flushSession(t) {").contains("await settleTyping(t);"));
        assert!(body("async function barTargets() {").contains("await settleTyping(t);"));
        let apply = body("async function applyPend(t, piece) {");
        assert!(apply.contains("rangeTargets(t.id, t.base, piece.from, piece.to)"));
        assert!(apply.contains("const ops = [...targets.pre];"), "the splits ride in front");
        assert!(apply.contains("await sendTxn(ops,"), "quietly, like the typing it belongs to");
        // An unused pending piece reaches nothing.
        assert!(UI_HTML.contains("if (shownLength(span) === 0 && !span.contains(sel.anchorNode)) span.remove();"));

        // Highlight is shown in the field...
        assert!(body("function typeBlocksFor(model) {")
            .contains(r##"if (r.highlight) piece.style.backgroundColor = "#" + r.highlight;"##));
        assert!(!UI_HTML.contains("letter spacing, highlight,"), "and no longer listed as a thing the preview lacks");

        // ...and the transaction a pending piece becomes is one the engine
        // takes, landing on those characters and no others: "two", typed
        // after "one " with bold and a highlight pending.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let made = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"one two"}}]}"#,
            )
            .expect("a text box");
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the new shape's id")
            .to_string();
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[
                    {{"split_run":{{"target":"{id}:p0:r0","at":4}}}},
                    {{"set_run_style":{{"target":"{id}:p0:r1","bold":true}}}},
                    {{"set_run_highlight":{{"target":"{id}:p0:r1","color_rgb":"FFE94A"}}}}
                ]}}"#
            ))
            .expect("the pending piece's transaction");
        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
            .expect("the text view");
        let first = text.split(r#""text":"one ""#).nth(1).expect("the untouched half");
        let first = first.split(r#""text":"two""#).next().expect("up to the typed half");
        assert!(first.contains(r#""b":false"#) && first.contains(r#""highlight":null"#), "{text}");
        let second = text.split(r#""text":"two""#).nth(1).expect("the typed half");
        assert!(second.contains(r#""b":true"#) && second.contains(r#""highlight":"FFE94A""#), "{text}");
    }

    /// **A highlight can be taken off again.** Asked for directly: "in
    /// highlighting add a none / no highlight button that removes the
    /// highlighting". The highlighter's palette has the same "none" row
    /// the fill and background palettes have, and it sends the op's own
    /// way of saying none -- `color_rgb: null`, which the engine learned
    /// for this (op set 0.22). Before that a highlight, once on, could
    /// only be recoloured.
    #[test]
    fn the_highlighter_can_take_a_highlight_off() {
        let pick = UI_HTML.split("function pickHighlight(anchor) {").nth(1).expect("pickHighlight");
        let pick = pick.split("\n}\n").next().expect("its body");
        assert!(pick.contains(r#"none: "No highlight","#), "the palette offers it");
        assert!(pick.contains(r#"barRuns("set_run_highlight", () => ({ color_rgb: hex }));"#));
        // "None" must not become the remembered colour of the highlighter.
        assert!(pick.contains("if (hex) lastHlHex = hex;"));
        // The palette's own none row hands its caller null.
        assert!(UI_HTML.contains(r#"$("palNone").addEventListener("click", () => choosePaletteColour(null));"#));

        // And null is something the engine takes, and acts on.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let made = engine
            .apply_transaction(
                r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"lit"}}]}"#,
            )
            .expect("a text box");
        let id = made
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the new shape's id")
            .to_string();
        let mut highlight = |value: &str| {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_run_highlight":{{"target":"{id}:p0:r0","color_rgb":{value}}}}}]}}"#
                ))
                .expect("a highlight op");
            engine
                .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
                .expect("the text view")
        };
        let on = highlight(r#""FFE94A""#);
        assert!(on.contains(r#""highlight":"FFE94A""#), "{on}");
        let off = highlight("null");
        assert!(off.contains(r#""highlight":null"#), "{off}");
    }

    /// **A picture can be selected, moved and resized.** Reported: "when I
    /// open a Google Slides [deck] I can't adjust/edit the images, they are
    /// stuck in place". Nothing about that deck was unusual -- its images
    /// are ordinary `p:pic` elements -- but the engine's shape view did not
    /// answer for a picture, so the page had no box to draw a selection on,
    /// and `set_shape_transform` did not accept one, so there was nothing
    /// to send had it been selected. Both are fixed in the engine; here the
    /// page's own part is held, and the round trip is run on a deck with
    /// pictures the way the page runs it: ask the slide what is on it, ask
    /// for a picture's box, move it, ask again.
    #[test]
    fn a_picture_can_be_selected_moved_and_resized() {
        // The page asks the shape view about every object on the slide and
        // draws a box for whatever answers with one -- no kind is left out.
        let load = UI_HTML.split("async function loadShapes() {").nth(1).expect("loadShapes");
        assert!(load.contains(r#"JSON.stringify({ kind: "shape", object_id: s.id })"#));
        let paint = UI_HTML.split("function paintOverlay() {").nth(1).expect("paintOverlay");
        let paint = paint.split("\n}\n").next().expect("its body");
        assert!(paint.contains("if (!x || !x.off || !x.ext || slideCx <= 0 || slideCy <= 0) continue;"));
        assert!(!paint.contains(r#"kind === "sp""#) && !paint.contains("kind !=="), "a box for every kind that has one");

        // A picture resizes in proportion by a corner, and the drag and the
        // op get their box from the one function.
        let ext = UI_HTML.split("function reshapedBox(it, d) {").nth(1).expect("reshapedBox");
        let ext = ext.split("\n}\n").next().expect("its body");
        assert!(ext.contains(r#"if (d.hx && d.hy && w0 > 0 && h0 > 0 && (it.kind === "pic") !== !!d.shift) {"#));
        for user in ["function paintDrag() {", "async function dragEnd() {", "function paintFrame() {"] {
            let body = UI_HTML.split(user).nth(1).expect("a user of it");
            assert!(body.split("\n}\n").next().expect("its body").contains("draggedBox("), "{user}");
        }

        // The engine's side, on a real deck with two pictures.
        let deck = include_bytes!("../../../corpus/00_smoke/anim-media.pptx");
        let blobs = [Blob {
            name: "document",
            bytes: deck,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
        let slide = engine.model_view(r#"{"kind":"slide","index":0}"#).expect("the slide view");
        let id = slide
            .split(r#""shapes":[{"object_id":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the first object on the slide")
            .to_string();
        assert!(slide.contains(&format!(r#"{{"object_id":"{id}","node_kind":"pic"}}"#)), "{slide}");
        let shape = |engine: &mut Engine| {
            engine
                .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
                .expect("the shape view answers for a picture")
        };
        assert!(shape(&mut engine).contains(r#""xfrm":{"off":{"x":"#), "a box to select");
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":250000,"y":350000}},"ext_emu":{{"cx":2000000,"cy":1500000}}}}}}]}}"#
            ))
            .expect("the picture moves and resizes");
        let moved = shape(&mut engine);
        assert!(moved.contains(r#""off":{"x":250000,"y":350000}"#), "{moved}");
        assert!(moved.contains(r#""ext":{"cx":2000000,"cy":1500000}"#), "{moved}");
    }

    /// **An edit redraws in place: nothing goes blank and nothing fades.**
    /// Reported: "whenever I make changes to anything like a textbox or
    /// image the slide like blinks when I click off and all of the slides
    /// on the left seem to do the same". Three things did it, and each is
    /// pinned shut here:
    ///
    /// - the slide replayed its fade-up animation every time it was drawn,
    ///   including when it was the same slide drawn again after an edit;
    /// - every edit forgot ALL the thumbnails, so each went back to a
    ///   placeholder and was fetched again;
    /// - the strip rebuilt every row on every repaint, and a thumbnail
    ///   faded in whenever its element was created.
    ///
    /// Now the same slide drawn again is decoded first and swapped in with
    /// no animation; an edit marks only the slides whose parts it changed
    /// as out of date, and those keep their old picture until the new one
    /// arrives; rows are kept from one repaint to the next; and a
    /// thumbnail fades in only where there was no picture before.
    #[test]
    fn an_edit_redraws_in_place_without_a_blink() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        // The slide: turned to, it fades up; drawn again, it does not.
        let show = body("async function showSlide(n) {");
        assert!(show.contains("const refresh = !movedSlide && !img.hidden && !!img.dataset.url;"));
        let fade = show.find(r#"img.classList.add("in");"#).expect("the fade-up");
        let guard = show.find("if (!refresh) {\n      // Restart the fade-up").expect("guarded by !refresh");
        assert!(guard < fade, "the fade is only for a slide that was turned to");
        assert_eq!(show.matches(r#"img.classList.add("in");"#).count(), 1);
        assert!(
            show.contains("await Promise.race([ready.decode(), new Promise((go) => setTimeout(go, 300))]);"),
            "the new picture is ready before it is shown, and an unpainted page cannot stall the edit"
        );
        // The old picture is not given up before the new one is on screen.
        assert!(!show.contains("if (img.dataset.url) URL.revokeObjectURL(img.dataset.url);"));
        assert!(show.contains(r#"if (old) img.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });"#));

        // An edit: only the slides it changed are out of date.
        let post = body("async function postEdit(txn, label, group) {");
        assert!(post.contains("JSON.parse(body).dirty_parts"), "read from the engine's own result");
        assert!(post.contains("if (touched && !reshaped) staleThumbs(touched);\n  else dropThumbs();"));
        assert_eq!(post.matches("dropThumbs()").count(), 1, "everything is dropped only when it has to be");
        let after = body("async function refreshAfterEdits() {");
        assert!(after.contains("staleThumbs([current]);") && !after.contains("dropThumbs()"));
        // Out of date is not the same as gone: the picture stays in the cache.
        let stale = body("function staleThumbs(indices) {");
        assert!(stale.contains("if (thumbCache.has(i)) thumbStale.add(i);"));
        assert!(!stale.contains("thumbCache.delete") && !stale.contains("revokeObjectURL"));

        // The strip keeps its rows, and a picture is replaced inside its own element.
        let strip = body("function paintStrip() {");
        assert!(strip.contains("kids.push(makeThumb(i, had.get(String(i))));"));
        assert!(strip.contains("setChildren(win, kids);") && !strip.contains("win.replaceChildren(...kids)"));
        let row = body("function makeThumb(i, old) {");
        assert!(row.contains("else if (img.dataset.url !== cached) showThumb(img, cached);"));
        let pump = UI_HTML.split("function pumpThumbs() {").nth(1).expect("pumpThumbs");
        assert!(pump.contains("if (img) showThumb(img, url);"), "a new picture goes into the element that is there");
        // A fade only where there was no picture.
        assert!(UI_HTML.contains(".thumb img.fresh { animation: fadeIn"));
        assert!(!UI_HTML.contains("display: block; border-radius: 4px; animation: fadeIn"));
        assert!(body("function showThumb(img, url) {").contains(r#"img.classList.remove("fresh");"#));
        // The selection outlines are kept in place the same way.
        assert!(body("function paintOverlay() {").contains("setChildren(ov, boxes);"));
    }

    /// **Up and Down change slides: Down is next, Up is previous.** First
    /// asked for the other way round ("up - next slide, down - before
    /// slide"), then settled: "flip it so down is next and up is previous"
    /// -- which is also the way the strip runs. With a shape selected the
    /// arrows still move the shape; in a text field they are the field's
    /// own; in the slide show they page the same way.
    #[test]
    fn down_is_the_next_slide_and_up_the_previous() {
        assert!(UI_HTML.contains(
            r#"case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1); break;"#
        ));
        assert!(UI_HTML.contains(
            r#"case "ArrowLeft":  case "ArrowUp":   case "PageUp":   showSlide(current - 1); break;"#
        ));
        // The slide show pages the same way round.
        assert!(UI_HTML.contains(
            r#"case "ArrowRight": case "ArrowDown": case "PageDown": case " ": case "Enter": presentNext(); break;"#
        ));
        assert!(UI_HTML.contains(r#"case "ArrowLeft": case "ArrowUp": case "PageUp": case "Backspace":"#));
        // A selected shape takes the arrows first, and a field before that.
        let keys = UI_HTML.split(r#"document.addEventListener("keydown", (e) => {"#).last().expect("the key handler");
        let field = keys.find("e.target.isContentEditable) return;").expect("fields keep their keys");
        let nudge = keys.find(r#"if (selectedId && e.key.startsWith("Arrow")) {"#).expect("a selected shape is moved");
        let page = keys
            .find(r#"case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1);"#)
            .expect("then paging");
        assert!(field < nudge && nudge < page);
        // And the help says so.
        assert!(UI_HTML.contains("<td>Previous / next slide (with nothing selected)</td>"));
    }

    /// **The slide does not change size when something is selected or
    /// typed in.** Reported: "whenever I click on a text box it adjusts the
    /// slide to be smaller, then when I click on it again to type the slide
    /// gets bigger ... I need it so that the slide does not change size
    /// whenever I click on something to edit it". The format bar wrapped
    /// onto a second row when a selection's controls did not fit, and the
    /// slide gave up that row's height. Measured before the fix in a 990px
    /// window: 44px with nothing selected, 77px with a text box selected,
    /// 44px while typing. The bar is now one row of a fixed height that
    /// never wraps; what does not fit scrolls sideways.
    #[test]
    fn the_format_bar_is_one_fixed_row_so_the_slide_never_changes_size() {
        let css = UI_HTML.split("  #fmtBar {\n").nth(1).expect("the bar's rule");
        let css = css.split('}').next().expect("a closed rule");
        assert!(css.contains("flex-wrap: nowrap;"), "{css}");
        assert!(css.contains("height: 58px; box-sizing: border-box;"), "a fixed height, not a minimum: {css}");
        assert!(!css.contains("min-height"), "{css}");
        assert!(css.contains("overflow-x: auto; overflow-y: hidden;"), "too much scrolls, it does not grow: {css}");
        assert!(UI_HTML.contains("#fmtBar > * { flex: none; }"), "controls keep their size rather than squash");
        assert!(!UI_HTML.contains("flex-wrap: wrap;\n    padding: 5px 12px"), "the wrapping rule is gone");
        // The wheel reaches what is off the edge, and the edge says there is more.
        assert!(UI_HTML.contains(r#"$("fmtBar").addEventListener("wheel", (e) => {"#));
        assert!(UI_HTML.contains("function paintBarEdges() {"));
        let sync = UI_HTML.split("function syncBar() {").nth(1).expect("syncBar");
        assert!(sync.split("
}
").next().expect("its body").contains("setTimeout(paintBarEdges, 0);"));
    }

    /// **Tables and charts move as one, like pictures.** Asked for in
    /// those words. Two kinds were stuck: a table or chart inside an opened
    /// deck (a graphic frame the shape view would not describe and
    /// `set_shape_transform` would not move), and one made from the Insert
    /// menu (forty separate shapes, moved a cell at a time). Now the engine
    /// describes and moves frames and groups, the page draws one box per
    /// top-level object, and Insert builds a table, chart or diagram as one
    /// group. A piece of a group is typed in by double-clicking it.
    #[test]
    fn tables_and_charts_move_as_one() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        // One box per top-level object.
        assert!(body("function paintOverlay() {").contains("if (s.depth !== 0) continue;"));
        // Insert builds one group, and selects it.
        let build = body("async function buildShapesNow(specs, label, asOne) {");
        assert!(build.contains("{ group_shapes: { targets: ids } }"));
        assert!(build.contains("await selectShape(group);"));
        for insert in ["async function insertTable(", "async function insertChart(", "async function insertDiagram("] {
            let f = UI_HTML.split(insert).nth(1).expect("the insert function");
            let f = f.split("\n}\n").next().expect("its body");
            assert!(f.contains(r#""add_shape", true)"#), "{insert} builds one group");
        }
        // Typing reaches a piece of a group, placed where it really is.
        assert!(body("function memberAt(id, clientX, clientY) {").contains("membersOf(g).filter"));
        // (A picture's double-click crops it instead.)
        assert!(UI_HTML.contains("        else typeAt(id, e.clientX, e.clientY);"));
        assert!(body("function layoutTypeBox() {").contains("const inGroup = !!s && s.depth > 0 && !!slideBox(s);"));
        // A table frame has no resize corner.
        assert!(body("function paintFrame() {").contains(r#"(it.kind === "graphicFrame" && it.frame === "table")"#));

        // The engine's side, on a slide with a table frame and a group.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let made = engine
            .apply_transaction(
                r#"{"ops":[
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":1000000,"y":1000000},"ext_emu":{"cx":1000000,"cy":500000},"text":"a"}},
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":2000000,"y":1000000},"ext_emu":{"cx":1000000,"cy":500000},"text":"b"}}
                ]}"#,
            )
            .expect("two cells");
        let ids: Vec<String> = made
            .split(r#""created":""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_string))
            .collect();
        let grouped = engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
                ids[0], ids[1]
            ))
            .expect("grouped as the page groups them");
        let group = grouped
            .split(r#""created":""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the group's id")
            .to_string();
        let view = |engine: &mut Engine, id: &str| {
            engine
                .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
                .expect("the shape view answers")
        };
        assert!(view(&mut engine, &group).contains(r#""bounds":{"x":1000000,"y":1000000,"cx":2000000,"cy":500000}"#));
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","off_emu":{{"x":3000000,"y":2000000}}}}}}]}}"#
            ))
            .expect("the group moves");
        // A cell moved with it, and says where it is now.
        let cell = view(&mut engine, &ids[1]);
        assert!(cell.contains(r#""bounds":{"x":4000000,"y":2000000,"cx":1000000,"cy":500000}"#), "{cell}");
    }

    /// **A Themes button with twelve to choose from, and a way back.**
    #[test]
    fn themes_are_offered_drawn_applied_and_taken_off() {
        let _guard = lock_globals();
        let port = start_test_server();
        open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
        let get = |path: &str| http_call(port, "GET", path);
        let text = |path: &str| String::from_utf8_lossy(&get(path).1).into_owned();

        assert_eq!(text("/api/themes").matches(r#""id":""#).count(), 12);
        for theme in &xenon_core::themes::DECK_THEMES {
            let (code, card) = get(&format!("/api/theme/preview?id={}", theme.id));
            assert_eq!(code, 200, "{}", theme.id);
            assert!(card.starts_with(b"\x89PNG"), "{}", theme.id);
        }
        assert_eq!(get("/api/theme/preview?id=none").0, 404);

        let plain = get("/api/slide?n=0&scale=1").1;
        assert!(text("/api/deck").contains(r#""theme":null,"original_look":false"#));
        let set = |id: &str| http_post(port, "/api/edit", &format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#)).0;
        assert_eq!(set("espresso"), 200);
        assert!(text("/api/deck").contains(r#""theme":"espresso","original_look":true"#));
        assert!(get("/api/slide?n=0&scale=1").1 != plain, "the slide shows it");
        assert_eq!(set("original"), 200);
        assert!(get("/api/slide?n=0&scale=1").1 == plain, "and shows the original again");

        // One button on the bar, out of the way while text is being typed.
        assert_eq!(UI_HTML.matches(r#"id="fbThemes""#).count(), 1);
        assert!(UI_HTML.contains(r#"$("fbThemes").hidden = textMode;"#));
    }

    /// **The whole slide is in view in any window.** What it may be tall
    /// is the stage less the arrows under it: "100%" left those out, and
    /// in a short window the slide's top went behind the bar.
    #[test]
    fn the_slide_leaves_room_for_the_arrows_under_it() {
        assert!(UI_HTML.contains("container-type: size;"));
        assert!(UI_HTML.contains("max-height: max(80px, calc(100cqh - 52px));"));
    }

    /// **Almost every feature has an icon.** Every named button wears one
    /// (or a letter that is its picture: B, I, U, the A of text colour),
    /// and every icon that is asked for is in the set.
    #[test]
    fn every_button_and_menu_choice_has_an_icon_that_exists() {
        let have = |name: &str| UI_HTML.contains(&format!(r#"data-i="{name}""#));
        let table = |start: &str| {
            let rest = UI_HTML.split(start).nth(1).expect("the table");
            rest.split("\n};").next().expect("its end")
        };
        let mut asked: Vec<&str> = Vec::new();
        for start in ["const ICON_FOR = {", "const HEAD_ICON = {"] {
            for piece in table(start).split("': \"").skip(1) {
                asked.push(piece.split('"').next().expect("a name"));
            }
        }
        for piece in UI_HTML.split(", ic: \"").skip(1) {
            asked.push(piece.split('"').next().expect("a name"));
        }
        assert!(asked.len() > 150, "found {}", asked.len());
        for name in asked {
            assert!(have(name), "no icon called {name}");
        }
        for at in 1..=7 {
            assert!(have(&format!("weight{at}")), "line weight {at}");
        }

        let wears = table("const ICON_FOR = {");
        // These are their own picture.
        let own = [
            "homeBtn", "fbB", "fbI", "fbU", "fbColor", "fbAlign", "styB", "styI", "styU",
            "startOpen", "startNew", "toolRect", "toolEllipse",
        ];
        let markup = UI_HTML.split("<script>").next().expect("the markup");
        for button in markup.split("<button").skip(1) {
            let tag = button.split('>').next().expect("a tag");
            let Some(id) = tag.split(" id=\"").nth(1).and_then(|rest| rest.split('"').next()) else {
                continue;
            };
            assert!(own.contains(&id) || wears.contains(&format!("'#{id}'")), "{id} has no icon");
        }

        // Every choice of the text dropdowns, too.
        let menus = UI_HTML.split("function openListMenu() {").nth(1).expect("the menus");
        let menus = menus.split("\n/// ").next().expect("their end");
        for line in menus.lines().filter(|l| l.trim_start().starts_with("[\"") || l.contains(", false, [[")) {
            for choice in line.split("), \"").skip(1) {
                let name = choice.split('"').next().expect("a name");
                assert!(have(name), "no icon called {name}");
            }
        }
    }

    /// **The box being typed in is the colour of what is behind it.**
    /// Reported: "when typing with colored text the textbox turns black ...
    /// keep the textbox white while typing unless of course the textbox's
    /// color is changed by the user", and then: "match text box colors to
    /// background colors". The veil used to be guessed from the TEXT's
    /// colour (light text, so a dark veil), which is how yellow text on a
    /// white slide got a black box. It is now what the slide shows there:
    /// the shape's own fill, else the shape under it, else the slide's
    /// background as the engine reports it -- white where none is set.
    /// The text's colour decides nothing unless a picture is behind it.
    #[test]
    fn the_typing_box_is_the_colour_of_what_is_behind_it() {
        fn body(start: &str) -> &'static str {
            let rest = UI_HTML.split(start).nth(1).unwrap_or_else(|| panic!("{start} is in the page"));
            rest.split("\n}\n").next().expect("a closed body")
        }
        let behind = body("function colourBehind(s) {");
        let own = behind.find("if (own) return own;").expect("the shape's own fill first");
        let under = behind.find("const hex = solid(under);").expect("then the shape under it");
        let slide = behind.find("slideFlags[current].background").expect("then the slide's background");
        assert!(own < under && under < slide, "in that order");
        assert!(behind.contains(r#"if (!back) return "FFFFFF";"#), "white when nothing says otherwise");
        assert!(!behind.contains("hexLuma") && !behind.contains("ink"), "the text's colour is not consulted");

        let layout = body("function layoutTypeBox() {");
        assert!(layout.contains("const behind = colourBehind(s);"));
        // The one place the text's colour picks light or dark: nothing is known.
        let known = layout.split("} else {").next().expect("the known-colour branch");
        assert!(!known.contains("rgba(22, 20, 30"), "a known colour is never swapped for a dark veil");
        assert!(UI_HTML.contains("background: v.background || null,"), "read from the slide view");

        // The engine's side of it: the slide view reports the background and
        // follows the op that sets it.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let view = |engine: &mut Engine| engine.model_view(r#"{"kind":"slide","index":0}"#).expect("the slide view");
        let blank = view(&mut engine);
        assert!(blank.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#), "{blank}");
        engine
            .apply_transaction(r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"0F172A"}}}]}"#)
            .expect("a dark slide");
        let dark = view(&mut engine);
        assert!(dark.contains(r#""background":{"kind":"solid","srgb":"0F172A"}"#), "{dark}");
    }

    /// **A dropdown's sections are rows to press, and its button is never
    /// dead.** Reported as "shape and text dropdowns are grey and not
    /// working": the Shape and Text buttons were disabled until something
    /// was selected, and when they did open, what they showed was a list
    /// of small grey capitals -- section headings styled for a long panel,
    /// which in a dropdown read as disabled items. The buttons now always
    /// open (with nothing selected, onto a line saying so), and the
    /// headings are menu rows that open one at a time.
    #[test]
    fn a_dropdowns_sections_are_menu_rows_and_its_button_always_opens() {
        let sync = UI_HTML.split("function syncBar() {").nth(1).expect("syncBar");
        let sync = sync.split("\n}\n").next().expect("its body");
        assert!(!sync.contains(".disabled"), "no bar button is greyed out by the selection");
        assert!(!sync.contains("closeOptions()"), "and none shuts itself");
        assert!(UI_HTML.contains(r#"<div id="noSel" class="hint">Nothing is selected."#));

        let css = UI_HTML.split("  #edit h2 {").nth(1).expect("the row's rule");
        let css = css.split('}').next().expect("a closed rule");
        assert!(css.contains("color: var(--ink);"), "as bright as any menu row: {css}");
        assert!(!css.contains("uppercase") && !css.contains("--ink-dim"), "not a dim heading: {css}");
        assert!(UI_HTML.contains("#edit h2:hover { background:"), "a row answers the pointer");

        // One section open at a time.
        let click = UI_HTML.split("function initFolding() {").nth(1).expect("initFolding");
        let click = click.split("\n}\n").next().expect("its body");
        assert!(click.contains("if (opening) shutOtherSections(h2);"));
        let open = UI_HTML.split("function openOptions(name) {").nth(1).expect("openOptions");
        assert!(open.split("\n}\n").next().expect("its body").contains("tidySections(name);"));
    }

    /// Every colour control opens the same palette: a grid of common
    /// colours, and the exact-value entry the panel has always had.
    #[test]
    fn every_colour_control_opens_the_one_palette() {
        for needed in [
            r#"id="palette""#,
            r#"id="palGrid""#,
            r#"id="palHex""#,
            r#"id="palNative" type="color""#,
            "function openPalette",
            "const PAL_GREYS",
            "const PAL_VIVID",
        ] {
            assert!(UI_HTML.contains(needed), "the palette needs {needed}");
        }
        // The seven colour boxes of the panel are all wired to it.
        let fields = UI_HTML.split("const COLOUR_FIELDS = {").nth(1).expect("the field table");
        let fields = fields.split("};").next().expect("a closed table");
        for id in ["bgHex", "fillHex", "gradTo", "lnHex", "txHex", "tHl", "pBulClr"] {
            assert!(fields.contains(id), "{id} should open the palette");
            assert!(UI_HTML.contains(&format!(r#"id="{id}""#)), "{id} is a real box");
        }
        // No other colour box exists that was left out.
        assert_eq!(UI_HTML.matches(r#"placeholder="RRGGBB""#).count(), 8, "seven boxes and the palette's own");
    }

    /// **Insert offers what the engine can really make, and says what the
    /// rest is.** Shapes are `add_shape` plus a preset the renderer draws;
    /// a line is the engine's own `line` kind; a table, a chart and a
    /// diagram are built from those same shapes -- and the page says so in
    /// words where it offers them, because their names would otherwise
    /// promise PowerPoint's own table, chart and SmartArt objects.
    #[test]
    fn insert_builds_only_from_shapes_the_engine_can_make() {
        for needed in [
            r#"id="fbInsert""#,
            r#"id="insertPop""#,
            r#"data-draw="line""#,
            r#"data-arrow="end""#,
            r#"id="tblGrid""#,
            r#"data-chart="column""#,
            r#"data-diagram="process""#,
            "async function buildShapes",
            "function chartSpecs",
            "function diagramSpecs",
            "async function insertTable",
        ] {
            assert!(UI_HTML.contains(needed), "Insert needs {needed}");
        }
        // Every outline the menu offers is one the renderer draws -- the
        // engine's own list, read from its refusal of a preset it lacks.
        let supported = engine_supported_geometries();
        let mut offered = 0;
        for piece in UI_HTML.split(r#"data-preset=""#).skip(1) {
            let preset = piece.split('"').next().expect("a closed attribute");
            assert!(
                supported.iter().any(|s| s == preset),
                "Insert offers the outline {preset:?}, which the renderer would draw as a plain box"
            );
            offered += 1;
        }
        assert!(offered >= 10, "the gallery should offer a real choice, found {offered}");
        // The builders make nothing but shapes: no op is named in them that
        // writes a table, a chart or a diagram part.
        let build = UI_HTML.split("async function buildShapes").nth(1).expect("buildShapes");
        let build = build.split("\n/// A line from where the drag began").next().expect("its body");
        assert!(build.contains("add_shape"), "everything inserted is an add_shape");
        for honest in [
            "not PowerPoint's own table, chart and SmartArt objects".to_lowercase(),
            "it is a drawing of your numbers, not a chart linked to a spreadsheet".to_string(),
        ] {
            assert!(
                UI_HTML.to_lowercase().contains(&honest),
                "the page must say what these are: {honest:?}"
            );
        }
    }

    /// **Copy, cut, paste and several shapes at once.** A cut is carried out
    /// when it is pasted, as one transaction; a paste onto another slide is
    /// the engine's own `duplicate_shape` with a destination; and nothing
    /// here keeps a copy of document content in the page.
    #[test]
    fn the_clipboard_is_made_of_engine_ops_and_holds_only_ids() {
        for needed in [
            "function copySelection",
            "async function pasteClip",
            "async function pasteSlide",
            "function selectAllShapes",
            "function marqueeStart",
            r#"id="fbEdit""#,
            r#"id="marquee""#,
            "duplicate_shape: { target, slide: current }",
            "reorder_slide",
            "duplicate_slide",
        ] {
            assert!(UI_HTML.contains(needed), "the clipboard needs {needed}");
        }
        // What is remembered is which shapes or which slide -- ids -- never
        // their markup, and never through the system clipboard, which would
        // be document content leaving the page by a route nothing audits.
        assert!(!UI_HTML.contains("navigator.clipboard"), "no system clipboard access");
        let copy = UI_HTML.split("function copySelection(cut) {").nth(1).expect("copySelection");
        let copy = copy.split("\n}\n").next().expect("its body");
        assert!(copy.contains(r#"kind: "shapes", ids"#) && copy.contains(r#"kind: "slide", id:"#));
        // A cut on another slide is copies plus deletes in ONE transaction.
        let paste = UI_HTML.split("async function pasteClipNow() {").nth(1).expect("pasteClip");
        let paste = paste.split("\n}\n").next().expect("its body");
        assert!(paste.contains("delete_shape") && paste.matches("postEdit(").count() == 1);
    }

    /// A transition control applies when it is changed and the slide plays
    /// the result -- a direction that waited for a second button read, to
    /// anyone who did not press it, as a control that did nothing.
    #[test]
    fn a_transition_applies_as_it_is_chosen_and_is_shown() {
        assert!(UI_HTML.contains(r#"for (const id of ["trDir", "trSpeed", "trBlack"]) $(id).addEventListener("change", applyTransitionNow);"#));
        assert!(UI_HTML.contains("function previewTransition"));
        assert!(!UI_HTML.contains(r#"id="applyAdvance""#), "no second button to forget");
        // The preview moves the engine's own picture; it draws nothing.
        let preview = UI_HTML.split("function previewTransition(t) {").nth(1).expect("previewTransition");
        let preview = preview.split("\n}\n").next().expect("its body");
        assert!(preview.contains(r#"$("slide")"#) && preview.contains(".animate("));
        // Every direction the menu offers is one the engine accepts.
        for dir in ["up", "left", "down", "right", "horizontal_out", "horizontal_in", "vertical_out", "vertical_in"] {
            assert!(UI_HTML.contains(&format!(r#"["{dir}", "#)), "direction {dir} is offered");
        }
    }

    /// **Formatting reaches exactly the selected characters.** With text
    /// selected in the typing field, a run the selection only partly covers
    /// is split by the engine first and the style applied to the piece --
    /// splits and styles in ONE transaction, so a refusal leaves no run
    /// cut in two for nothing. And the six controls most used on text are
    /// shown again at the box being typed in, wired to the bar's own
    /// functions rather than to copies of them.
    #[test]
    fn formatting_applies_to_the_selected_text_and_is_offered_at_the_text() {
        let range = UI_HTML.split("function rangeTargets(").nth(1).expect("rangeTargets");
        let range = range.split("\n}\n").next().expect("its body");
        assert!(range.contains("split_run"), "a partly covered run is split, not styled whole");
        // The last selected run is cut before the first, and the keys allow
        // for the shift cutting the first one causes.
        let last = range.find("last.b < last.r.text.length").expect("the last run's cut");
        let first = range.find("first.a > 0").expect("the first run's cut");
        assert!(last < first, "cut the last run first: cutting the first renumbers the rest");
        assert!(range.contains("h.ri + shift"));
        // Counted in characters, the unit the op takes -- not UTF-16 units.
        assert!(range.contains("[...text.slice(0, n)].length"));

        // One transaction: the splits ride in front of the style ops.
        for body in ["async function barRuns(", "async function barToggle("] {
            let f = UI_HTML.split(body).nth(1).expect("the function");
            let f = f.split("\n}\n").next().expect("its body");
            assert!(f.contains("...t.pre"), "{body} must post the splits with its ops");
            assert_eq!(f.matches("textEdit(").count(), 1, "{body} posts once");
        }

    }

    /// Left, centre, right and justify: ONE Align button in the bar and one
    /// at the text, each opening the same dropdown of four -- never four
    /// buttons in a row. Each value is one the engine's
    /// `set_paragraph_align` accepts. With a caret and no selection the
    /// paragraph aligned is the caret's, not the whole box.
    #[test]
    fn alignment_is_one_button_with_four_choices_in_the_bar_and_at_the_text() {
        assert_eq!(UI_HTML.matches(r#"<button id="fbAlign" class="fb alignBtn""#).count(), 1);
        assert!(UI_HTML.contains(
            r#"$("fbAlign").addEventListener("click", () => openAlignMenu($("fbAlign")));"#
        ));
        assert!(UI_HTML.contains(
            r#"const ALIGN_CHOICES = [["left", "Left"], ["center", "Centre"], ["right", "Right"], ["justify", "Justify"]];"#
        ));
        let menu = UI_HTML.split("function openAlignMenu(anchor) {").nth(1).expect("openAlignMenu");
        let menu = menu.split("\n}\n").next().expect("its body");
        assert!(menu.contains(r#"barParas("set_paragraph_align", { align: value })"#));
        // The separate buttons are gone, from both places.
        for old in ["fbAlL", "fbAlC", "fbAlR", "fbAlJ", "mtAlL", "mtAlC", "mtAlR", "mtAlJ"] {
            assert!(!UI_HTML.contains(&format!(r#"id="{old}""#)), "{old} should be in the dropdown now");
        }
        // The four values are the engine's own.
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let mut refusal = |value: &str| {
            engine
                .apply_transaction(&format!(
                    r#"{{"ops":[{{"set_paragraph_align":{{"target":"00000000000000000000000000000000:p0","align":"{value}"}}}}]}}"#
                ))
                .expect_err("no such shape")
                .record()
                .to_string()
        };
        for value in ["left", "center", "right", "justify"] {
            // Refused for the missing shape, never for the alignment word.
            let record = refusal(value);
            assert!(record.contains("resolves to no shape"), "{value}: {record}");
        }
        // ...which a word the engine does NOT know is: the check above can fail.
        let record = refusal("sideways");
        assert!(!record.contains("resolves to no shape"), "{record}");
        let targets = UI_HTML.split("async function barTargets() {").nth(1).expect("barTargets");
        let targets = targets.split("\n}\n").next().expect("its body");
        assert!(targets.contains("textRange(model, from, from).paras"), "a caret aligns its own paragraph");
    }

    /// **No panel on the right.** Asked for directly: the panel "takes up
    /// too much space", so "no more options button -- just have all of the
    /// tabs within it at the top with a dropdown of all of the features
    /// within the tab". Slide, Shape and Text are three buttons on the bar;
    /// each opens the same sections that tab held, as a dropdown fixed over
    /// the page, so the slide keeps all its room. Everything the tabs had
    /// is reachable again; nothing is parked.
    #[test]
    fn the_three_tabs_are_dropdowns_on_the_bar_and_there_is_no_side_panel() {
        for (id, opt) in [("optSlide", "slide"), ("optShape", "shape"), ("optText", "text")] {
            assert_eq!(
                UI_HTML.matches(&format!(r#"<button id="{id}" class="fb optBtn" type="button" data-opt="{opt}""#)).count(),
                1,
                "{id}"
            );
        }
        assert!(!UI_HTML.contains("More options") && !UI_HTML.contains("Slide options"));
        assert!(!UI_HTML.contains("editBtn"), "the panel's own button is gone");
        assert!(!UI_HTML.contains("parked"), "nothing is parked");
        // The sections live where they did; what holds them is positioned
        // over the page instead of beside the stage.
        let css = UI_HTML.split("  #edit {").nth(1).expect("the options' own rule");
        let css = css.split('}').next().expect("a closed rule");
        assert!(css.contains("position: fixed"), "a dropdown floats; it does not take room: {css}");
        assert!(!css.contains("flex: none"), "it is no longer a column of the layout");
        for section in ["<h2>This slide</h2>", "<h2>Transition</h2>", "<h2>Position &amp; size</h2>", "<h2>Fill</h2>", "<h2>Arrange</h2>", "<h2>Run style</h2>", "<h2>Paragraph</h2>", "<h2>Text box</h2>"] {
            assert!(UI_HTML.contains(section), "{section} is still offered");
        }
        // One opener, one closer; a press anywhere else shuts it.
        let open = UI_HTML.split("function openOptions(name) {").nth(1).expect("openOptions");
        let open = open.split("\n}\n").next().expect("its body");
        assert!(open.contains("showTab(name);") && open.contains("panel.style.maxHeight"));
        assert!(UI_HTML.contains(
            r##"if (optionsOpen && !e.target.closest("#edit, .optBtn, #palette, #menu")) closeOptions();"##
        ));
        assert!(UI_HTML.contains(
            r#"for (const b of document.querySelectorAll(".optBtn")) {
  b.addEventListener("click", () => openOptions(b.dataset.opt));"#
        ));
    }

    /// **While text is being typed, the bar is the text's alone -- and has
    /// everything that can be done to text.** In so many words: "whenever a
    /// user is interacting with the text they will only see the top bar
    /// options with all of the text related features". The insert, slide,
    /// shape and arrange controls step aside for as long as a typing
    /// session is open; there is no second toolbar at the text; and every
    /// text op the engine has is composed from the text group's own
    /// functions. A setting this preview cannot draw says so in its menu
    /// and again in the status line.
    #[test]
    fn while_typing_the_bar_is_text_only_and_has_every_text_feature() {
        let sync = UI_HTML.split("function syncBar() {").nth(1).expect("syncBar");
        let sync = sync.split("\n}\n").next().expect("its body");
        assert!(sync.contains("const textMode = !!typing;"));
        // `hidden` on a bar button has to win over the rule that lays the
        // buttons out, or the two tab buttons stay on screen while typing.
        assert!(UI_HTML.contains("#fmtBar button[hidden] { display: none; }"));
        for hidden in [
            r#"$("fgInsert").hidden = textMode;"#,
            r#"$("optSlide").hidden = textMode;"#,
            r#"$("optShape").hidden = textMode;"#,
            r#"$("fgShape").hidden = textMode || !info || (!!picked1 && NO_FILL_KINDS.includes(picked1.kind));"#,
            r#"$("fgArrange").hidden = textMode || !selectedId;"#,
        ] {
            assert!(sync.contains(hidden), "{hidden}");
        }
        for gone in ["textPop", "mtFont", "mtAlign", "placeTextPop"] {
            assert!(!UI_HTML.contains(gone), "{gone}: one place for text controls, not two");
        }
        let bar = UI_HTML.split("// --- The format bar ---").nth(1).expect("the bar's script");
        let bar = bar.split("// --- Picking, moving and resizing").next().expect("its end");
        for op in [
            "set_run_style", "set_run_font", "set_run_highlight", "set_run_strike", "set_run_caps",
            "set_run_spacing", "set_run_baseline", "set_run_underline", "set_run_hyperlink",
            "set_paragraph_align", "set_paragraph_bullet", "set_paragraph_level",
            "set_paragraph_line_spacing", "set_paragraph_space_before", "set_paragraph_space_after",
            "set_paragraph_direction", "set_shape_text_anchor", "set_shape_autofit",
            "set_shape_text_wrap", "set_shape_text_columns", "set_shape_text_vertical",
        ] {
            assert!(bar.contains(op), "the text bar should offer {op}");
        }
        let ops = engine_supported_ops();
        for op in ["set_run_strike", "set_paragraph_level", "set_shape_text_vertical", "set_run_hyperlink"] {
            assert!(ops.iter().any(|o| o == op), "{op} is the engine's");
        }
        assert!(UI_HTML.contains("not shown in this preview") && UI_HTML.contains("const GAP_NOTE = "));
        for id in ["fbStrike", "fbSpacing", "fbCase", "fbBox", "fbLink", "fbList", "fbAlign"] {
            assert_eq!(UI_HTML.matches(&format!(r#"<button id="{id}""#)).count(), 1, "{id}");
        }
        // With a shape merely selected the text group shows its few most
        // used controls, so the shape's own still fit; the rest wait for
        // the typing.
        assert!(UI_HTML.contains("#fmtBar:not(.textMode) #fbStrike"));
    }

    #[test]
    fn open_deck_reports_the_engines_own_slide_count() {
        let _guard = lock_globals();
        let _exclusive = exclusive();
        let path = corpus("three-slides.pptx");
        let count = open_deck(&path.to_string_lossy()).expect("a real corpus deck opens");
        assert_eq!(count, 3, "three-slides.pptx really has three slides");

        let state = deck_state_json();
        assert!(state.contains(r#""open":true"#), "state: {state}");
        assert!(state.contains(r#""slide_count":3"#), "state: {state}");
    }

    /// A path that is not a package must surface as a real error, not a
    /// panic and not a silently-empty session.
    #[test]
    fn open_deck_on_a_missing_file_is_an_error_not_a_panic() {
        let _exclusive = exclusive();
        let err = open_deck("no-such-deck-anywhere.pptx").expect_err("missing file must fail");
        assert!(err.contains("cannot read"), "message: {err}");
    }

    /// **The VV-INV-1 property, tested rather than asserted in prose**: the
    /// bytes this viewer would serve for a slide are byte-identical to what
    /// a caller gets from `Engine::render_png` directly. If this crate ever
    /// grew its own drawing path, re-encode step, or "helpful" fallback
    /// image, this test is what fails.
    #[test]
    fn served_slide_bytes_are_byte_identical_to_engine_render_png() {
        let _guard = lock_globals();
        let _exclusive = exclusive();
        let path = corpus("ascii-text.pptx");
        open_deck(&path.to_string_lossy()).expect("fixture opens");

        let via_viewer = {
            let mut guard = SESSION.lock().expect("lock");
            let session = guard.as_mut().expect("session open");
            session
                .engine
                .render_png(0, r#"{"scale":1}"#)
                .expect("slide 0 renders")
        };

        // A second, entirely independent engine over the same bytes.
        let bytes = std::fs::read(&path).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut independent = Engine::open(&blobs, "{}").expect("independent open");
        let direct = independent
            .render_png(0, r#"{"scale":1}"#)
            .expect("slide 0 renders");

        assert_eq!(
            via_viewer, direct,
            "the viewer must serve engine pixels verbatim (VV-INV-1)"
        );
        assert!(
            via_viewer.starts_with(&[0x89, b'P', b'N', b'G']),
            "and they must really be PNG bytes"
        );
    }

    /// **The render cache must never outlive its deck.** Opening a
    /// different deck bumps the generation and drops every entry; serving a
    /// previous deck's slide bytes for the current one would be a
    /// correctness bug, not a staleness annoyance.
    #[test]
    fn opening_a_different_deck_invalidates_every_cached_render() {
        let _guard = lock_globals();
        let first = corpus("ascii-text.pptx");
        open_deck(&first.to_string_lossy()).expect("first deck opens");

        let gen_before = {
            let mut cache = RENDER_CACHE.lock().expect("cache lock");
            let c = cache.as_mut().expect("cache initialised by open_deck");
            c.entries.insert((0, 1.0f64.to_bits()), vec![0xAA; 32]);
            c.bytes_held = 32;
            c.generation
        };

        let second = corpus("three-slides.pptx");
        open_deck(&second.to_string_lossy()).expect("second deck opens");

        let cache = RENDER_CACHE.lock().expect("cache lock");
        let c = cache.as_ref().expect("cache present");
        assert!(c.entries.is_empty(), "a deck change must drop every cached render");
        assert_eq!(c.bytes_held, 0, "byte accounting must reset with the map");
        assert_ne!(c.generation, gen_before, "generation must advance");
    }

    /// **The VV-INV-3 property**: the verify body this crate would return
    /// is the engine's own report string, unmodified.
    #[test]
    fn served_verify_body_is_the_engines_own_report_verbatim() {
        let _guard = lock_globals();
        let _exclusive = exclusive();
        let path = corpus("three-slides.pptx");
        open_deck(&path.to_string_lossy()).expect("fixture opens");

        let via_viewer = {
            let mut guard = SESSION.lock().expect("lock");
            let session = guard.as_mut().expect("session open");
            session.engine.verify("{}").expect("verify runs")
        };

        let bytes = std::fs::read(&path).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut independent = Engine::open(&blobs, "{}").expect("independent open");
        let direct = independent.verify("{}").expect("verify runs");

        assert_eq!(
            via_viewer, direct,
            "the viewer must serve the report verbatim (VV-INV-3)"
        );
        assert!(
            via_viewer.contains("skipped_detectors"),
            "and it must be the real SPEC-06 report shape: {via_viewer}"
        );
    }

    /// **VV-INV-3 across the new transport.** Moving `Engine::verify` onto a
    /// worker thread so the page can show progress must not put a single
    /// byte between the engine and the browser. This drives the real HTTP
    /// surface over a real loopback socket -- start, poll, fetch result --
    /// and compares the bytes that came back off the wire against what an
    /// entirely independent `Engine` produces for the same deck. It also
    /// checks the *old* synchronous endpoint against the same ground truth,
    /// so the two paths cannot quietly diverge.
    #[test]
    fn served_job_result_is_byte_identical_to_engine_verify() {
        let _guard = lock_globals();
        let _exclusive = exclusive();
        let path = corpus("three-slides.pptx");

        // Ground truth: a second engine over the same bytes, built here and
        // never touched by the server.
        let bytes = std::fs::read(&path).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut independent = Engine::open(&blobs, "{}").expect("independent open");
        let direct = independent.verify("{}").expect("verify runs");

        open_deck(&path.to_string_lossy()).expect("fixture opens");
        let port = start_test_server();

        let (code, started) = http_call(port, "POST", "/api/verify/start");
        assert_eq!(code, 200, "start: {}", String::from_utf8_lossy(&started));
        let job = job_id_of(&started);

        let status = poll_until_terminal(port);
        assert!(
            status.contains(r#""state":"done""#),
            "the job must reach done: {status}"
        );

        let (code, via_job) = http_call(port, "GET", &format!("/api/verify/result?job={job}"));
        assert_eq!(code, 200, "result: {}", String::from_utf8_lossy(&via_job));
        assert_eq!(
            via_job,
            direct.as_bytes(),
            "the polled job must deliver Engine::verify's bytes verbatim (VV-INV-3)"
        );

        // The synchronous endpoint has to agree with both, or there are now
        // two report paths and only one of them is tested.
        let (code, via_sync) = http_call(port, "GET", "/api/verify");
        assert_eq!(code, 200);
        assert_eq!(
            via_sync,
            direct.as_bytes(),
            "GET /api/verify must still be the same bytes (VV-INV-3)"
        );

        // And the status line's byte count has to describe the bytes really
        // sent, so the page's "969 KB report" claim is the server's own.
        assert!(
            status.contains(&format!(r#""byte_len":{}"#, direct.len())),
            "byte_len must equal the report length {}: {status}",
            direct.len()
        );
    }

    /// The job's observable lifecycle, which is the whole point of the
    /// endpoint: a caller can always tell idle from running from finished,
    /// a stale job id is refused rather than answered with someone else's
    /// report, and cancelling a finished job is an error rather than a
    /// silent success.
    #[test]
    fn verify_job_lifecycle_is_observable_and_refuses_stale_ids() {
        let _guard = lock_globals();
        let _exclusive = exclusive();
        let path = corpus("ascii-text.pptx");
        open_deck(&path.to_string_lossy()).expect("fixture opens");
        let port = start_test_server();

        let (code, body) = http_call(port, "GET", "/api/verify/status");
        assert_eq!(code, 200);
        assert_eq!(
            String::from_utf8_lossy(&body),
            r#"{"state":"idle"}"#,
            "a freshly opened deck has no verify job"
        );

        let (code, body) = http_call(port, "GET", "/api/verify/result");
        assert_eq!(code, 400, "no job means no result, not an empty 200");
        assert!(String::from_utf8_lossy(&body).contains("no verify job has been started"));

        let (code, started) = http_call(port, "POST", "/api/verify/start");
        assert_eq!(code, 200);
        let job = job_id_of(&started);

        let status = poll_until_terminal(port);
        assert!(status.contains(r#""state":"done""#), "status: {status}");
        assert!(status.contains(r#""elapsed_ms""#), "status: {status}");
        assert!(
            status.contains(&format!(r#""job":{job}"#)),
            "the status must name the job it describes: {status}"
        );

        let (code, body) = http_call(
            port,
            "GET",
            &format!("/api/verify/result?job={}", job.saturating_add(999)),
        );
        assert_eq!(code, 400, "a stale job id must not be served this report");
        assert!(String::from_utf8_lossy(&body).contains("is not the current job"));

        let (code, body) = http_call(port, "POST", "/api/verify/cancel");
        assert_eq!(code, 400, "a finished job cannot be cancelled");
        assert!(String::from_utf8_lossy(&body).contains("already finished"));
    }

    /// **The hostile-deck discipline, made mechanical.** Shape names and
    /// diagnostic messages from an untrusted `.pptx` reach this page. Every
    /// one of them goes through `textContent` or an attribute assignment;
    /// none of the sinks below appears anywhere in the page, so a deck
    /// cannot inject markup through a diagnostic payload. The origin checks
    /// are VV-INV-2's other half: a page that loads nothing off-machine
    /// names no off-machine origin.
    #[test]
    fn the_page_uses_no_markup_sink_and_names_no_off_machine_origin() {
        for sink in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "eval(",
            "new Function(",
        ] {
            assert!(
                !UI_HTML.contains(sink),
                "ui.html must never route engine-derived text through {sink}"
            );
        }
        // **Deliberately blunt: no off-machine origin may appear anywhere in
        // this page, in any position.** This fired once on a `placeholder`
        // attribute reading "https://…" in the hyperlink box -- inert text
        // the browser never fetches, and arguably a false positive. The
        // placeholder was reworded rather than the check narrowed, because
        // a rule that admits "origins are fine in *these* positions" is a
        // rule whose exceptions have to be re-audited every time the page
        // grows, and this one does not.
        //
        // The page still *handles* off-machine URLs: `set_run_hyperlink`
        // takes one the user types at runtime and puts it in a transaction.
        // That URL is never fetched by the page, never becomes a `src` or
        // an `href`, and never appears in this file -- which is exactly the
        // distinction this check keeps sharp.
        //
        // **One host IS named, on purpose, and only as a guard.**
        // `docs.google.com` appears where the page checks that a pasted
        // link is a Google Slides presentation, before it sends the browser
        // to that presentation's download address in a new tab
        // (`the_google_slides_link_is_the_pages_only_way_off_this_machine`
        // pins how narrow that is). No scheme-and-host literal is written
        // even there: the address is rebuilt at runtime from the parsed
        // link's own origin, so the blunt check below holds unchanged.
        for origin in ["http://", "https://", "//cdn", "//unpkg", "//fonts."] {
            assert!(
                !UI_HTML.contains(origin),
                "VV-INV-2: the page must name no off-machine origin, found {origin}"
            );
        }
    }

    /// **The footer's honesty, held to the code.** SPEC-09's v0.2 surface is
    /// still wider than this slice, and the page's own scope line says so.
    /// This test couples the two directions in both senses: the line must
    /// keep naming what is genuinely absent, *and* those things must really
    /// still be absent -- and the capabilities it now claims must really be
    /// present. A scope line is only worth having if changing the code
    /// without changing it fails a build.
    ///
    /// The list of absences shrank this run, deliberately and with the code
    /// to match: a selection overlay and an editing surface now exist. What
    /// remains absent is narrower and is asserted structurally below rather
    /// than taken on the sentence's word.
    #[test]
    fn the_pages_scope_line_still_matches_what_the_page_can_actually_do() {
        let scope = UI_HTML
            .split(r#"<span id="scope">"#)
            .nth(1)
            .and_then(|tail| tail.split("</span>").next())
            .expect("the footer's scope line");

        for absent in [
            "no report export",
            "no before/after compare",
            // "no slide delete or reorder" used to be here. It came out
            // when those three ops landed -- not to quiet the guard, but
            // because the line no longer says it: a denial that is no
            // longer true is the one thing this test must NOT keep
            // enforcing. The claim that replaced it is checked below,
            // against the endpoints, the same way every other positive
            // claim in this line is.

        ] {
            assert!(
                scope.contains(absent),
                "the scope line must keep naming {absent:?} as not implemented: {scope}"
            );
        }

        // **No report export, proven rather than promised.** The page holds
        // the verbatim report in `reportText`; an export would have to turn
        // that into a file, and the only way to do that in a browser is to
        // build a Blob or a data: URL from it. Neither construct appears, so
        // the claim is structural: there is no code path by which the report
        // could leave the page as a file.
        assert!(
            !UI_HTML.contains("new Blob("),
            "the page builds no file from data it holds; a report export would need one"
        );
        assert!(
            !UI_HTML.contains("data:text") && !UI_HTML.contains("data:application"),
            "no data: URL export path may appear while the scope line denies one"
        );

        // **No before/after compare.** The word appears exactly once in the
        // whole page -- in the scope line, denying the feature. A compare
        // view would name itself somewhere: a button, a handler, a CSS class.
        // (An earlier draft of this test looked for the word "baseline" and
        // matched `align-items: baseline` in the stylesheet; a check that
        // can be tripped by unrelated CSS proves nothing, which is why the
        // count is pinned to the one deliberate occurrence instead.)
        assert_eq!(
            UI_HTML.matches("compare").count(),
            1,
            "the only mention of compare must be the scope line denying it"
        );

        // **VV-INV-1 stays structural.** The selection overlay is DOM boxes
        // positioned from the engine's own xfrm -- never a drawing surface.
        // A <canvas> in this page would be the second rendering path the
        // invariant exists to forbid, whatever it was drawn with.
        assert!(
            !UI_HTML.contains("<canvas") && !UI_HTML.contains("getContext("),
            "a drawing surface exists now, which VV-INV-1 forbids outright"
        );

        // What the line *claims*, checked to be real.
        assert!(
            UI_HTML.contains("/api/browse"),
            "the line claims browsing; the page must really call the browse endpoint"
        );
        assert!(
            UI_HTML.contains(r#"id="present""#) && UI_HTML.contains("requestFullscreen"),
            "the line claims a presentation mode"
        );
        assert!(
            UI_HTML.contains("/api/save/bytes") && UI_HTML.contains("/api/save/to"),
            "the line claims saving a copy, by download and to a path"
        );
        assert!(
            scope.contains("virtualiz"),
            "the scope line should say the lists virtualize: {scope}"
        );
        // The line claims a deck can be created here, not only opened --
        // which is only true if the start screen's second choice reaches a
        // real endpoint.
        assert!(
            scope.contains("create a deck"),
            "the scope line must say a deck can be created: {scope}"
        );
        assert!(
            UI_HTML.contains("/api/new"),
            "the line claims creating a deck; the page must really call the endpoint"
        );
        // The line now claims the three slide-lifecycle ops where it used
        // to deny two of them, so each has to be real in the page.
        assert!(
            scope.contains("delete, duplicate and reorder slides"),
            "the scope line must say what it can now do to slides: {scope}"
        );
        for op in ["delete_slide", "duplicate_slide", "reorder_slide"] {
            assert!(
                UI_HTML.contains(op),
                "the line claims {op}; the page must really compose it"
            );
        }
        assert!(
            UI_HTML.contains("/api/verify/status") && UI_HTML.contains("/api/verify/cancel"),
            "the page must really poll and really offer a cancel"
        );
    }

    /// **The editing surface claims exactly the engine's op set -- no more,
    /// and no invented sixth op.**
    ///
    /// A page that offered an op the engine does not have would be building
    /// a transaction the engine will reject, and dressing a capability the
    /// engine lacks as one it has. This asserts all five are present and
    /// that no other `set_*`/`add_*`/`delete_*` op name is composed here.
    ///
    /// **This test fired when the op set grew from three to five, which is
    /// what it is for.** DM-REQ-17 makes extending the SPEC-09 supervision
    /// view a *condition* of growing the op set ("must extend the ChangeSet
    /// mapping and the SPEC-09 supervision view together"), so this file is
    /// where that condition is enforced for the view half: the page and the
    /// engine's `SUPPORTED_OPS` cannot drift apart without a red test.
    #[test]
    fn the_edit_panel_composes_exactly_the_engines_current_op_set() {
        // **The list is the engine's, read at runtime, not a copy kept
        // here.** This test previously held its own transcription of every
        // op name. That made it a second place to update, and it fired --
        // correctly but uselessly -- every time the op set grew, with the
        // fix each time being to paste the new names in. Asking the engine
        // turns the same guard into one that cannot go stale: if a future
        // op is added and the page does not offer it, this fails on its
        // own, which is exactly the DM-REQ-17 obligation it exists to
        // enforce ("must extend the ChangeSet mapping and the SPEC-09
        // supervision view together").
        let ops = engine_supported_ops();
        assert!(
            ops.len() >= 73,
            "the engine should report its whole op set; got {ops:?}"
        );
        for op in &ops {
            assert!(
                UI_HTML.contains(op.as_str()),
                "the engine offers {op} but the page does not compose it"
            );
        }

        // No write primitive exists for any of these, so no op does
        // either; the page composing one would be building a transaction
        // the engine must refuse. Each is checked against the engine's own
        // list first, so this half cannot quietly become a tautology the
        // way it did when `set_run_font` graduated into a real op.
        // `delete_slide`/`reorder_slide`/`duplicate_slide` used to be
        // here. They are real ops now, and this list's own first
        // assertion is what said so -- it fired with "delete_slide is a
        // real op now; move it out of this list and into the page",
        // which is exactly the handoff it was written for.
        // Both halves of what the scope line still denies -- "no gradient
        // or picture fills" -- rather than only the gradient half it
        // happened to list before.
        // The fill kinds no primitive can write. `set_shape_gradient` and
        // then `set_shape_picture_fill` each left this list when they
        // became real, and the list's own first assertion is what
        // reported each one.
        for absent in ["set_shape_pattern_fill", "set_shape_group_fill"] {
            assert!(
                !ops.iter().any(|op| op == absent),
                "{absent} is a real op now; move it out of this list and into the page"
            );
            assert!(
                !UI_HTML.contains(absent),
                "{absent} is not in the engine's op set; the page must not compose it"
            );
        }

        // And the scope line has to say how many it means, because
        // "editing" with no qualifier reads as "any editing". Checked
        // against the real count rather than a remembered word.
        let spelled = match ops.len() {
            23 => "twenty-three",
            35 => "thirty-five",
            38 => "thirty-eight",
            39 => "thirty-nine",
            40 => "forty",
            45 => "forty-five",
            51 => "fifty-one",
            56 => "fifty-six",
            57 => "fifty-seven",
            60 => "sixty",
            61 => "sixty-one",
            64 => "sixty-four",
            69 => "sixty-nine",
            72 => "seventy-two",
            73 => "seventy-three",
            74 => "seventy-four",
            75 => "seventy-five",
            77 => "seventy-seven",
            78 => "seventy-eight",
            n => panic!("no spelling pinned for {n} ops; add one and update the scope line"),
        };
        // Phrased for a reader ("Seventy-two editing operations"), so the
        // check is case-blind and looks for that phrase rather than the
        // engine's own shorthand.
        assert!(
            UI_HTML
                .to_lowercase()
                .contains(&format!("{spelled} editing operations")),
            "the page must say it offers {spelled} editing operations"
        );
    }

    /// **No two functions in the page may share a name.**
    ///
    /// The page is one classic script, where two `function f()`
    /// declarations are not an error -- the later one silently wins.
    /// This file had exactly that: a no-argument `refreshDeck` and a
    /// later `refreshDeck(index)`, so the boot call `refreshDeck()`
    /// reached the indexed one with `undefined`, `Math.min(undefined,
    /// n)` gave `NaN`, and `current` was `NaN` from the moment the deck
    /// loaded. The visible symptom was a counter reading "NaN / 4"; the
    /// real cost was that every feature keyed on the current slide --
    /// the whole edit panel among them -- was dead until the user
    /// clicked a thumbnail.
    ///
    /// Nothing about that is visible in a diff, a review or a test of
    /// either function on its own, which is why the guard is a scan of
    /// the whole file rather than a test of the one that broke.
    #[test]
    fn no_function_name_is_declared_twice_in_the_page() {
        let mut seen: Vec<&str> = Vec::new();
        let mut twice: Vec<&str> = Vec::new();
        // Declarations only (`function name(`), not expressions assigned
        // to a `const`, which the engine would reject outright.
        for (at, _) in UI_HTML.match_indices("function ") {
            let rest = &UI_HTML[at + "function ".len()..];
            let Some(open) = rest.find('(') else { continue };
            let name = rest[..open].trim();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            {
                continue;
            }
            if seen.contains(&name) {
                if !twice.contains(&name) {
                    twice.push(name);
                }
            } else {
                seen.push(name);
            }
        }
        assert!(
            twice.is_empty(),
            "these function names are declared more than once, and the              later declaration silently wins: {twice:?}"
        );
        // The scan has to have found the page's functions at all, or an
        // empty result would read as a pass.
        assert!(
            seen.len() > 60,
            "the scan found only {} function declarations; it is probably              no longer matching the page",
            seen.len()
        );
    }

    /// **The page's copy of the adjust-guide table matches the
    /// engine's.**
    ///
    /// The panel enables one handle box per guide the selected shape's
    /// preset defines, which means it needs the same table
    /// `xenon_model::edit::preset_adjust_guides` holds -- and the
    /// engine does not publish that table over HTTP, so the page keeps
    /// a copy. A copy that drifted would grey out a handle that works,
    /// or offer one the engine then refuses.
    ///
    /// Parsed out of the page rather than re-typed here, so this test
    /// is checking the literal the browser actually runs.
    #[test]
    fn the_pages_adjust_guide_table_matches_the_engines() {
        let key = "const ADJUST_GUIDES = {";
        let from = UI_HTML.find(key).expect("the page keeps a guide table") + key.len();
        let len = UI_HTML[from..].find("};").expect("a closed object literal");
        let body = &UI_HTML[from..from + len];

        // `preset: ["a", "b"],` — one entry per preset with handles.
        let mut page: Vec<(String, Vec<String>)> = Vec::new();
        for entry in body.split(']') {
            let Some((head, guides)) = entry.split_once('[') else {
                continue;
            };
            let preset = head
                .trim_matches(|c: char| c == ',' || c.is_whitespace() || c == ':')
                .to_string();
            if preset.is_empty() {
                continue;
            }
            page.push((
                preset,
                guides
                    .split(',')
                    .map(|g| g.trim().trim_matches('"').to_string())
                    .filter(|g| !g.is_empty())
                    .collect(),
            ));
        }
        assert!(
            page.len() >= 10,
            "the scan found only {} presets; it is no longer matching the page",
            page.len()
        );

        for (preset, guides) in &page {
            let engine = xenon_core::shape_kind::preset_adjust_guides(preset)
                .unwrap_or_else(|| panic!("the page lists {preset}, the engine does not know it"));
            assert_eq!(
                guides.as_slice(),
                engine,
                "{preset}: the page offers {guides:?}, the engine defines {engine:?}"
            );
        }

        // And the other direction: every preset the shape menu offers
        // and the engine gives handles to must be in the page's table,
        // or the panel would grey out a handle that works.
        for op in engine_supported_ops() {
            if op != "set_shape_geometry" {
                continue;
            }
            // The menu's own values are the option list; check each.
            for (preset, _) in SHAPE_MENU_PRESETS.iter().map(|p| (*p, ())) {
                let engine = xenon_core::shape_kind::preset_adjust_guides(preset)
                    .unwrap_or_else(|| panic!("{preset} is in the shape menu but has no table row"));
                let listed = page
                    .iter()
                    .find(|(p, _)| p == preset)
                    .map(|(_, g)| g.clone())
                    .unwrap_or_default();
                assert_eq!(
                    listed.as_slice(),
                    engine,
                    "{preset}: the page's table says {listed:?}, the engine {engine:?}"
                );
            }
        }
    }

    /// The presets the page's "Change to" menu offers, read out of the
    /// page itself.
    static SHAPE_MENU_PRESETS: std::sync::LazyLock<Vec<&'static str>> =
        std::sync::LazyLock::new(|| {
            let key = "<select id=\"geoPreset\">";
            let from = UI_HTML.find(key).expect("the shape menu") + key.len();
            let len = UI_HTML[from..].find("</select>").expect("a closed menu");
            UI_HTML[from..from + len]
                .split("<option value=\"")
                .skip(1)
                .filter_map(|o| o.split('"').next())
                .collect()
        });

    /// **The page-setup menu offers exactly the sizes the engine
    /// accepts, at exactly the engine's dimensions.**
    ///
    /// The menu sends a preset NAME and also uses each option's
    /// `data-cx`/`data-cy` to say which size the open deck already is.
    /// Both halves have to agree with `SLIDE_SIZE_PRESETS` -- a name the
    /// engine does not know is an op it will refuse, and a wrong
    /// dimension makes the panel describe the deck incorrectly. Read out
    /// of the page itself, in both directions.
    #[test]
    fn the_page_setup_menu_matches_the_engines_size_table() {
        let key = "<select id=\"pageSize\">";
        let from = UI_HTML.find(key).expect("the page-setup menu") + key.len();
        let len = UI_HTML[from..].find("</select>").expect("a closed menu");
        let menu: Vec<(String, i64, i64)> = UI_HTML[from..from + len]
            .split("<option value=\"")
            .skip(1)
            .map(|o| {
                let name = o.split('"').next().unwrap_or("").to_string();
                let num = |attr: &str| -> i64 {
                    o.split(attr)
                        .nth(1)
                        .and_then(|t| t.split('"').nth(1))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(-1)
                };
                (name, num("data-cx="), num("data-cy="))
            })
            .collect();

        let table = xenon_core::presentation::SLIDE_SIZE_PRESETS;
        assert_eq!(
            menu.len(),
            table.len(),
            "the menu offers {} sizes, the engine {}",
            menu.len(),
            table.len()
        );
        for (name, _ty, cx, cy) in table {
            let offered = menu
                .iter()
                .find(|(n, _, _)| n == name)
                .unwrap_or_else(|| panic!("the engine accepts {name:?} but the menu omits it"));
            assert_eq!(
                (offered.1, offered.2),
                (*cx, *cy),
                "{name}: the menu says {}x{}, the engine {cx}x{cy}",
                offered.1,
                offered.2
            );
        }
    }

    /// Every op name the engine admits, asked of the engine itself.
    ///
    /// There is no public accessor for the op set, but a refused
    /// transaction names it: `E_INVALID_ARG`'s record carries
    /// `"supported_ops":[...]`. Provoking one is a smaller price than
    /// keeping a second copy of the list in this file.
    /// Every preset outline the renderer draws, asked of the engine the
    /// same way: its refusal of a preset it lacks lists the ones it has.
    fn engine_supported_geometries() -> Vec<String> {
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let err = engine
            .apply_transaction(
                r#"{"ops":[{"set_shape_geometry":{"target":"00000000000000000000000000000000","preset":"xenon_no_such_outline"}}]}"#,
            )
            .expect_err("an unknown preset must be refused");
        let record = err.record().to_string();
        let key = r#""supported_geometries":["#;
        let from = record.find(key).expect("the refusal names the presets") + key.len();
        let len = record[from..].find(']').expect("a closed array");
        record[from..from + len]
            .split(',')
            .map(|name| name.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty())
            .collect()
    }

    fn engine_supported_ops() -> Vec<String> {
        let blobs = [Blob {
            name: "document",
            bytes: BLANK_DECK,
        }];
        let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
        let err = engine
            .apply_transaction(r#"{"ops":[{"xenon_no_such_op":{}}]}"#)
            .expect_err("an unknown op must be refused");
        let record = err.record().to_string();

        let key = r#""supported_ops":["#;
        let from = record.find(key).expect("the refusal names the op set") + key.len();
        let len = record[from..].find(']').expect("a closed array");
        record[from..from + len]
            .split(',')
            .map(|name| name.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty())
            .collect()
    }
}
