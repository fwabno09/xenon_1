//! Pictures for the editor's hand: a slide in layers, so that a shape
//! being dragged can be shown following the pointer, and a slide as it
//! would be after a change that has not been made yet.
//!
//! **Still the engine's pixels, and only the engine's (VV-INV-1).** Every
//! picture served here is what [`Engine::lift_shapes_png`](xenon_core::engine::Engine::lift_shapes_png)
//! or [`Engine::preview_png`](xenon_core::engine::Engine::preview_png)
//! returned, byte for byte. The page lays the layers one over another and
//! moves one of them while the pointer is down; it draws nothing itself,
//! and the moment the shape is let go the stage shows the engine's render
//! of the document as it then is, and nothing else.
//!
//! Neither call changes the document, so nothing here touches the render
//! cache, the saved state or the history.

use std::net::TcpStream;
use std::sync::Mutex;

use xenon_core::engine::{LiftJob, LiftedLayers};
use xenon_core::error::{XnCode, XnError};

use crate::http;
use crate::render::RENDER_CACHE;
use crate::session::SESSION;

/// The layers last asked for, kept so that their pictures can be fetched
/// by the answer that described them. One slot: only one thing is ever
/// held under the pointer.
struct Lifted {
    /// Names this answer, and the document it is an answer about: the
    /// render generation is part of it, so layers of a document that has
    /// since changed can never be served for the one that is open.
    key: String,
    layers: LiftedLayers,
}

static LIFTED: Mutex<Option<Lifted>> = Mutex::new(None);

fn refuse(stream: &mut TcpStream, status: u16, why: &str) -> std::io::Result<()> {
    let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(why));
    http::respond(stream, status, "application/json", body.as_bytes())
}

/// Object ids from a query value: hex, separated by commas. `None` for
/// anything else, so that nothing but ids ever reaches a key or the engine.
fn ids_of(raw: Option<&String>) -> Option<Vec<&str>> {
    let raw = raw.map_or("", String::as_str);
    if raw.is_empty() {
        return Some(Vec::new());
    }
    let ids: Vec<&str> = raw.split(',').collect();
    let hex =
        |id: &&str| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit());
    (ids.len() <= 256 && ids.iter().all(hex)).then_some(ids)
}

/// The largest scale a layer or a preview is drawn at. The stage's own
/// picture may be sharper than this; what is shown while a shape is held
/// is drawn quickly rather than finely.
const MAX_SCALE: f64 = 4.0;

/// The scale a request asks for its pictures at: `scale` in the query, 1
/// when there is none. `None` for a scale that is not a number between 0
/// and [`MAX_SCALE`].
fn scale_of(request: &http::Request) -> Option<f64> {
    match request.query.get("scale") {
        None => Some(1.0),
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s > 0.0 && *s <= MAX_SCALE),
    }
}

/// The render generation, and the stage's own picture of slide `slide` at
/// `scale` if it is in the cache (the page shows the slide before it asks
/// for anything here, so at the stage's own scale it usually is).
fn cached_full_render(slide: u32, scale: f64) -> (u64, Option<Vec<u8>>) {
    let Ok(cache) = RENDER_CACHE.lock() else {
        return (0, None);
    };
    cache.as_ref().map_or((0, None), |c| {
        (
            c.generation,
            c.entries.get(&(slide, scale.to_bits())).cloned(),
        )
    })
}

fn box_json(cut: Option<&xenon_core::engine::CutOut>) -> String {
    cut.map_or_else(
        || "null".to_string(),
        |c| {
            format!(
                r#"{{"x":{},"y":{},"w":{},"h":{}}}"#,
                c.x, c.y, c.width, c.height
            )
        },
    )
}

/// Draw a lift's pictures -- the slide as it is (unless `full` is
/// already in hand), the slide with the lifted shapes uncovered, and the
/// backdrop -- each on a thread of its own, and put the layers together.
/// They are independent renders of the job's own copy of the document, so
/// three of them take about as long as one.
fn draw_layers(job: &LiftJob, full: Option<Vec<u8>>) -> Result<LiftedLayers, XnError> {
    let (full, uncovered, backdrop) = std::thread::scope(|scope| {
        let uncovered = scope.spawn(|| job.uncovered());
        let backdrop = scope.spawn(|| job.backdrop());
        let full = match full {
            Some(png) => Ok(png),
            None => job.full(),
        };
        (full, uncovered.join(), backdrop.join())
    });
    // A render that panicked is reported, not passed on as a panic of
    // this request's thread.
    let lost = || {
        XnError::new(
            XnCode::Internal,
            "lift_shapes_png",
            "a render did not finish",
        )
    };
    let uncovered = uncovered.map_err(|_| lost())??;
    let backdrop = backdrop.map_err(|_| lost())??;
    Ok(LiftJob::layers(&full?, uncovered.as_deref(), backdrop))
}

/// `GET /api/lift?n=<slide>&ids=<id,id>&above=<id,id>&scale=<f>` -> where the layers
/// of [`Engine::lift_shapes_png`](xenon_core::engine::Engine::lift_shapes_png)
/// are, as JSON:
///
/// ```json
/// {"key":"..","width":960,"height":540,
///  "lifted":{"x":105,"y":105,"w":316,"h":211},"above":null}
/// ```
///
/// `lifted` and `above` are the boxes of those two layers in the slide's
/// picture, in its pixels; either is `null` when that layer is empty. The
/// pictures themselves are then fetched from [`serve_lift_png`] by `key`.
/// `scale` is the scale the layers are drawn at (1 when it is not given):
/// the page asks for the scale of the picture it is showing, so that the
/// slide does not change sharpness when a shape is picked up.
pub(crate) fn serve_lift(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
    let Some(slide) = request.query.get("n").and_then(|n| n.parse::<u32>().ok()) else {
        return refuse(stream, 400, "n must be a slide number");
    };
    let (Some(ids), Some(above)) = (
        ids_of(request.query.get("ids")),
        ids_of(request.query.get("above")),
    ) else {
        return refuse(stream, 400, "ids and above must be object ids");
    };
    if ids.is_empty() {
        return refuse(stream, 400, "ids names no shape");
    }
    let Some(scale) = scale_of(request) else {
        return refuse(stream, 400, "scale must be a number above 0, at most 4");
    };
    let (generation, full) = cached_full_render(slide, scale);
    // The engine is held only to make the job; the pictures are drawn
    // after it is let go, side by side.
    let job = {
        let Ok(guard) = SESSION.lock() else {
            return refuse(stream, 500, "session lock poisoned");
        };
        let Some(session) = guard.as_ref() else {
            return refuse(stream, 400, "no deck open");
        };
        session
            .engine
            .lift_job(slide, &format!(r#"{{"scale":{scale}}}"#), &ids, &above)
    };
    let layers = match job.and_then(|job| draw_layers(&job, full)) {
        Ok(layers) => layers,
        Err(e) => return http::respond(stream, 400, "application/json", e.record().as_bytes()),
    };
    let key = format!(
        "{generation}-{slide}-{scale}-{}-{}",
        ids.join("."),
        above.join(".")
    );
    let (width, height) = layers
        .lifted
        .as_ref()
        .or(layers.above.as_ref())
        .map_or((0, 0), |c| (c.full_width, c.full_height));
    let body = format!(
        r#"{{"key":"{key}","width":{width},"height":{height},"lifted":{},"above":{}}}"#,
        box_json(layers.lifted.as_ref()),
        box_json(layers.above.as_ref()),
    );
    if let Ok(mut slot) = LIFTED.lock() {
        *slot = Some(Lifted { key, layers });
    }
    http::respond(stream, 200, "application/json", body.as_bytes())
}

/// `GET /api/lift/png?key=<key>&layer=backdrop|lifted|above` -> one layer
/// of the answer [`serve_lift`] gave under `key`, as the engine's PNG.
/// `404` when that answer is no longer the one held (a newer lift took
/// its place) or the layer is empty.
pub(crate) fn serve_lift_png(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let key = request.query.get("key").map_or("", String::as_str);
    let layer = request.query.get("layer").map_or("", String::as_str);
    let png = {
        let Ok(slot) = LIFTED.lock() else {
            return refuse(stream, 500, "lift lock poisoned");
        };
        slot.as_ref()
            .filter(|held| held.key == key)
            .and_then(|held| match layer {
                "backdrop" => Some(held.layers.backdrop_png.clone()),
                "lifted" => held.layers.lifted.as_ref().map(|c| c.png.clone()),
                "above" => held.layers.above.as_ref().map(|c| c.png.clone()),
                _ => None,
            })
    };
    match png {
        Some(png) => http::respond(stream, 200, "image/png", &png),
        None => refuse(stream, 404, "that layer is not held"),
    }
}

/// `POST /api/preview?n=<slide>&scale=<f>` (body = a transaction) -> the
/// picture of that slide as it would be after the transaction, which is
/// NOT applied: [`Engine::preview_png`](xenon_core::engine::Engine::preview_png)'s
/// PNG, byte for byte, at `scale` (1 when it is not given). A transaction the engine would
/// refuse is refused here in the engine's own words.
pub(crate) fn serve_preview(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
    let Some(slide) = request.query.get("n").and_then(|n| n.parse::<u32>().ok()) else {
        return refuse(stream, 400, "n must be a slide number");
    };
    let Some(scale) = scale_of(request) else {
        return refuse(stream, 400, "scale must be a number above 0, at most 4");
    };
    let txn = String::from_utf8_lossy(&request.body);
    let job = {
        let Ok(guard) = SESSION.lock() else {
            return refuse(stream, 500, "session lock poisoned");
        };
        let Some(session) = guard.as_ref() else {
            return refuse(stream, 400, "no deck open");
        };
        session
            .engine
            .preview_job(&txn, slide, &format!(r#"{{"scale":{scale}}}"#))
    };
    // Drawn with the engine let go: a preview is asked for many times a
    // second while a shape is resized, and the edit that ends the drag
    // must not wait behind the last of them.
    let answered = job.run();
    match answered {
        Ok(png) => http::respond(stream, 200, "image/png", &png),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}
