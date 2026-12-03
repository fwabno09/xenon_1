//! Pictures of the open document: the engine's renders, served verbatim
//! (VV-INV-1) and kept in a cache that is dropped whenever the document
//! changes.

use std::collections::BTreeMap;
use std::net::TcpStream;
use std::sync::Mutex;

use crate::session::SESSION;
use crate::{http, recent};

/// Rendered PNG bytes, keyed by `(slide, scale-bits)`, behind their OWN
/// lock.
///
/// **Why a separate lock rather than a field on [`Session`](crate::session::Session).** Whatever
/// holds `SESSION` -- an edit, a verify -- would otherwise stand in front
/// of a cache HIT, which is microseconds of work. Split, an
/// already-rendered slide is served immediately no matter what else is in
/// flight, which is what makes stepping back and forth through a deck
/// feel instant after the first pass. (A render itself no longer holds
/// `SESSION`: see [`serve_slide`].) Measured on a
/// real 28-slide deck: cold 0.236s, cached 0.0068s, and 0.014s for a
/// cached slide requested while six renders were in flight.
///
/// **Generation-tagged, and that is the correctness part.** [`open_deck`](crate::session::open_deck)
/// bumps `generation` and drops the map *before* publishing the new
/// session, and a render that finishes after a deck change refuses to
/// store -- so a previous deck's slide can never be served for the current
/// one, the bug a naive `(slide, scale)` key would have had.
pub(crate) static RENDER_CACHE: Mutex<Option<RenderCache>> = Mutex::new(None);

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
pub(crate) static THUMB_WANTED: Mutex<Option<String>> = Mutex::new(None);

/// The largest render scale kept as a recent-list picture. The slide strip
/// asks for 0.28; the stage's full-size render is deliberately not kept.
pub(crate) const THUMB_MAX_SCALE: f64 = 0.5;

/// 256 MiB of PNG bytes -- generous for a deck at viewing scales, small
/// enough that a pathological 500-slide deck cannot exhaust a workstation.
const MAX_CACHE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct RenderCache {
    pub(crate) generation: u64,
    pub(crate) bytes_held: usize,
    pub(crate) entries: BTreeMap<(u32, u64), Vec<u8>>,
}

/// Drop every cached render and bump the generation, so an in-flight render
/// started against the previous document refuses to store its result.
///
/// Shared by [`serve_edit`](crate::document::serve_edit) and [`open_deck`](crate::session::open_deck)'s deck swap; the two have the
/// same requirement for the same reason, and having written it twice once
/// already is how the second copy would have drifted.
pub(crate) fn invalidate_renders() {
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

/// `GET /api/slide?n=<0-based>&scale=<f>` -> **engine PNG bytes, verbatim**.
///
/// This is VV-INV-1's whole enforcement surface: the response body is
/// exactly what [`Engine::render_png`](xenon_core::engine::Engine::render_png) returned, with no post-processing,
/// no re-encode, and no fallback drawing path if it fails. A render error
/// becomes a JSON error the page shows as text -- never a viewer-drawn
/// substitute image, which would be precisely the "second rendering
/// implementation" VV-INV-1 exists to forbid.
pub(crate) fn serve_slide(stream: &mut TcpStream, request: &http::Request) -> std::io::Result<()> {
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

    // The engine is held only for as long as it takes to copy out what
    // the picture needs; the picture itself is drawn here, on this
    // request's own thread, with the engine free for the next edit, the
    // next question and the next picture. Drawn under the lock, every
    // thumbnail stood in front of whatever the user did next.
    let job = {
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
        let opts = format!(r#"{{"scale":{scale}}}"#);
        session.engine.render_job(n, &opts)
    };
    let rendered = job.and_then(|job| job.run());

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

/// `GET /api/picture/whole?id=<object id>` -> a picture's WHOLE image,
/// uncropped, as a PNG at most 1600 pixels on its longer side: what the
/// crop view shows faintly round the part the frame keeps. `404` when
/// the picture's image is not one the engine can decode (the slide shows
/// a placeholder for those); the crop view then shows a plain box.
///
/// Reads only, and is not the slide: the slide on screen is still the
/// engine's own picture (VV-INV-1), and this image is editor chrome over
/// it for as long as the crop is being changed.
pub(crate) fn serve_picture_whole(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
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
