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
//!   the byte output of [`Engine::render_png`](xenon_core::engine::Engine::render_png). This crate contains no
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
//!   [`Engine::verify`](xenon_core::engine::Engine::verify)'s canonical JSON **byte-for-byte**, with no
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
//!   returns the `String` [`Engine::verify`](xenon_core::engine::Engine::verify) returned, byte-for-byte, and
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
//!   defensible only because [`server::serve`] binds loopback -- if that ever
//!   changes, this endpoint is the first thing that must not survive.
//! - **`/api/model` and `/api/edit`** are thin passthroughs to
//!   [`Engine::model_view`](xenon_core::engine::Engine::model_view) and [`Engine::apply_transaction`](xenon_core::engine::Engine::apply_transaction), with the same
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
//!   old file kept as a version of it). `/api/save/here` (Ctrl+S and
//!   saving automatically) writes over the deck's own file, which is kept
//!   as a version the first time and then every ten minutes.
//! - **`/api/versions` and `/api/version/...`** are the way back to those
//!   versions ([`versions`], [`version_routes`]): the list, the engine's
//!   own pictures of one, going back to one and opening one as a copy. A
//!   version is named by a number from the list, never by a path.
//!
//! The one correctness rule tying the editing surface to the rest of this
//! file: **a successful transaction invalidates every cached render**
//! ([`render::invalidate_renders`]), because the cache holds pictures of a document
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
//!   earlier [`Engine::render_png`](xenon_core::engine::Engine::render_png) call, stored and served back unmodified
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
//!   what to do ([`session::unsupported_reason`]) rather than with "not a ZIP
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

mod document;
mod files;
mod grammar;
mod http;
mod lift;
mod proof;
mod recent;
mod rename;
mod render;
mod save;
mod server;
mod session;
mod spell;
mod themes;
mod verify_job;
mod version_routes;
mod versions;

use std::path::PathBuf;
use std::process::ExitCode;

use crate::server::serve;
use crate::session::open_deck;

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
#[cfg(test)]
mod tests;
