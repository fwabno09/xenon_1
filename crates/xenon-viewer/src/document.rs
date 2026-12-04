//! Reading and changing the open document: SPEC-09's editing surface, over
//! the engine's own `model_view` / `apply_transaction` calls and nothing
//! else. This module parses neither the query nor the transaction, and
//! forwards the engine's own answer -- including its refusals -- unaltered.

use std::net::TcpStream;

use crate::render::invalidate_renders;
use crate::session::SESSION;
use crate::verify_job::VERIFY;
use crate::{http, proof};

/// `GET /api/model?q=<url-encoded query json>` -> **[`Engine::model_view`](xenon_core::engine::Engine::model_view)'s
/// JSON, byte-for-byte**.
///
/// Same posture as [`serve_verify`](crate::verify_job::serve_verify): the query string is forwarded to the
/// engine unexamined and the engine's answer is forwarded back unexamined.
/// The viewer does not know what a valid query kind is and must not learn --
/// `model_view` owns that grammar, and a viewer-side allowlist would go
/// stale the moment the engine grew a kind.
pub(crate) fn serve_model(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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

/// Ask the open document's engine something. `Ok(None)` means there was
/// no engine to ask and the reason has already been sent as the response.
fn ask_engine<T>(
    stream: &mut TcpStream,
    ask: impl FnOnce(&mut xenon_core::engine::Engine) -> T,
) -> std::io::Result<Option<T>> {
    let Ok(mut guard) = SESSION.lock() else {
        http::respond(
            stream,
            500,
            "application/json",
            br#"{"error":"session lock poisoned"}"#,
        )?;
        return Ok(None);
    };
    let Some(session) = guard.as_mut() else {
        http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"no deck open"}"#,
        )?;
        return Ok(None);
    };
    Ok(Some(ask(&mut session.engine)))
}

/// `GET /api/shapes?n=<slide>` -> **[`Engine::slide_shapes_json`](xenon_core::engine::Engine::slide_shapes_json),
/// byte-for-byte**: the slide's own view and the view of every shape on
/// it, in one answer -- and, for each shape that holds text, where its
/// text sits and what typing in it while it is empty will look like
/// (`text_boxes`), which is all the editor draws a "Click to add title"
/// prompt from; and, for each table, its grid and what each cell holds
/// and looks like (`tables`), which is what the editor lays the field for
/// a cell over the engine's picture by.
///
/// The page asks this after every edit. It used to ask [`serve_model`]
/// once for the slide and once more for each shape on it, which on a slide
/// of thirty shapes was thirty-one requests before the selection could be
/// drawn where the shape now was.
pub(crate) fn serve_shapes(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let Some(slide) = request.query.get("n").and_then(|n| n.parse::<u32>().ok()) else {
        return http::respond(
            stream,
            400,
            "application/json",
            br#"{"error":"n must be a slide number"}"#,
        );
    };
    let Some(answered) = ask_engine(stream, |engine| engine.slide_shapes_json(slide))? else {
        return Ok(());
    };
    match answered {
        Ok(json) => http::respond(stream, 200, "application/json", json.as_bytes()),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

/// `GET /api/slides` -> **[`Engine::slides_json`](xenon_core::engine::Engine::slides_json),
/// byte-for-byte**: the view of every slide, in order, in one answer --
/// what the strip marks each slide with, and what a slide show plays
/// between them.
pub(crate) fn serve_slides(stream: &mut TcpStream) -> std::io::Result<()> {
    let Some(json) = ask_engine(stream, xenon_core::engine::Engine::slides_json)? else {
        return Ok(());
    };
    http::respond(stream, 200, "application/json", json.as_bytes())
}

/// `GET /api/proof?n=<slide>` -> the spelling and grammar mistakes on a
/// slide, each with the boxes the engine drew those words in
/// ([`proof::slide_json`]). Reads only: the document, the render cache and
/// the saved file are none of them touched, which is why the lines can
/// appear in the editor and nowhere else.
///
/// The engine is held just long enough to lay the text out; the checking
/// is done after it is let go.
pub(crate) fn serve_proof(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let refuse =
        |stream: &mut TcpStream, body: &[u8]| http::respond(stream, 400, "application/json", body);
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
/// **[`Engine::apply_transaction`](xenon_core::engine::Engine::apply_transaction)'s result JSON, byte-for-byte**.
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
/// [`RENDER_CACHE`](crate::render::RENDER_CACHE) is now a picture of a document that no longer exists.
/// The generation is bumped and the map dropped on the success path --
/// exactly what [`open_deck`](crate::session::open_deck) does for a deck swap, for exactly the same
/// reason. The bump happens *after* the engine call returns `Ok`, so a
/// rejected transaction (which `apply_transaction` rolls back whole, per
/// DM-REQ-18) leaves the cache intact rather than throwing away renders
/// that are still correct.
///
/// Any in-flight or finished verify job is dropped for the same reason: a
/// report describes the document as it was, and letting the page keep
/// showing it beside an edited slide would be the quiet staleness VV-INV-3
/// exists to prevent.
pub(crate) fn serve_edit(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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
