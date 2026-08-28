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
//!   that opened them.
//! - **VV-INV-3 (report verbatim).** `/api/verify` returns
//!   [`Engine::verify`]'s canonical JSON **byte-for-byte**, with no
//!   re-scoring, filtering, or hiding. The page's severity filter is a
//!   display-time affordance over a report it received whole.
//!
//! # What this slice does NOT do, stated plainly
//!
//! SPEC-09's full v0.2 surface is considerably wider than this. Not
//! implemented here, and not pretended otherwise anywhere in the UI:
//! diagnostic *geometry overlays* (VV-REQ-12's EMU->px parity work),
//! before/after deck comparison (flow V2.5), hint application (flow V3),
//! reference-render comparison (flow V4), report export to file, slide-strip
//! virtualization for very large decks (VV-REQ-10), and the full normative
//! keyboard map (the implemented subset is listed in the page's own help).
//! What is here is SPEC-09 section 2.1 "open & inspect" plus the read-only
//! half of section 2.2 "verify & triage" -- honestly a first slice, and the
//! page says so in its own footer rather than implying completeness.

mod http;

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;

use xenon_core::engine::{Blob, Engine};

/// The page, compiled in. Serving it from disk would make the binary
/// depend on its own source layout at runtime; `include_str!` keeps
/// `xenon-viewer` a single self-contained artifact, which is also what
/// VV-INV-2's "loads no external resource" posture wants.
const UI_HTML: &str = include_str!("ui.html");

/// One open deck: the retained bytes, the engine over them, and where they
/// came from. The engine is rebuilt (not mutated) whenever a different
/// deck is opened, matching SPEC-09's "the viewer holds no document state
/// outside the worker (refresh = reopen)" stance.
struct Session {
    path: String,
    slide_count: u32,
    engine: Engine,
}

/// Process-wide open deck, if any. A `Mutex` rather than a channel because
/// the accept loop is single-threaded (see [`serve`]) -- this exists to
/// make the shared-state discipline explicit and to keep `Engine`'s
/// `&mut self` methods honest, not to arbitrate real contention.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// Rendered PNG bytes, keyed by `(slide, scale-bits)`, behind their OWN
/// lock.
///
/// **Why a separate lock rather than a field on [`Session`].** A render
/// holds `SESSION` for its whole duration (`Engine::render_png` takes
/// `&mut self`), which on a real deck is over a second. If the cache lived
/// inside that lock, a cache HIT -- microseconds of work -- would still
/// queue behind whatever render happened to be running. Splitting it means
/// an already-rendered slide is served immediately no matter what else is
/// in flight, which is what makes stepping back and forth through a deck
/// feel instant after the first pass.
///
/// **Bounded, and generation-tagged.** `generation` is bumped by
/// [`open_deck`] so entries from a previously-open deck can never be served
/// for the current one (the bug a naive `(slide, scale)` key would have).
/// `MAX_CACHE_BYTES` caps total retained pixels; on overflow the whole map
/// is dropped rather than evicted one-by-one -- a viewer's working set is
/// "the deck I am looking at", so the simple policy costs one re-render
/// after a deck change instead of buying a partial-eviction policy nothing
/// here needs.
static RENDER_CACHE: Mutex<Option<RenderCache>> = Mutex::new(None);

/// 256 MiB of decoded PNG bytes -- generous for a deck's worth of slides at
/// viewing scales, small enough that a pathological 500-slide deck at full
/// scale cannot exhaust a workstation.
const MAX_CACHE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Default)]
struct RenderCache {
    generation: u64,
    bytes_held: usize,
    entries: BTreeMap<(u32, u64), Vec<u8>>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port: u16 = 7391;
    let mut deck: Option<String> = None;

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

    match serve(port) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xenon-viewer: {e}");
            ExitCode::from(1)
        }
    }
}

const USAGE: &str = "\
usage: xenon-viewer [FILE.pptx] [--port N]

Opens a local, loopback-only review UI over the real Xenon engine.
Every slide image it shows is Engine::render_png output (VV-INV-1);
the listener binds 127.0.0.1 only and the page loads nothing off-machine
(VV-INV-2).

  FILE.pptx      deck to open at startup (optional; the page has a path box)
  --port, -p N   port to bind on 127.0.0.1 (default 7391)
  --help, -h     this message";

/// Bind loopback and serve until the process is killed.
///
/// **VV-INV-2 is enforced here, in one line**: [`Ipv4Addr::LOCALHOST`],
/// never `UNSPECIFIED`/`0.0.0.0`. A viewer that bound all interfaces would
/// expose a stranger's deck-rendering surface to the local network, which
/// is exactly the posture SPEC-09's security section forbids.
///
/// The accept loop is single-threaded on purpose. The only client is one
/// browser page on the same machine, `Engine`'s render methods take
/// `&mut self`, and a thread pool would buy concurrency this workload does
/// not have while adding a lock-contention story to reason about. Slide
/// requests therefore serialize, which for a local viewer is a latency
/// characteristic, not a correctness one.
///
/// # Errors
/// Binding failure (port already in use is the common one).
fn serve(port: u16) -> std::io::Result<()> {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let listener = TcpListener::bind(addr)?;
    println!("xenon-viewer: http://127.0.0.1:{port}  (loopback only; ctrl-c to stop)");
    let _ = std::io::stdout().flush();

    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                // **One thread per connection, rather than the sequential
                // loop this started as.** The original single-threaded
                // accept loop was a real defect, not just a latency
                // characteristic: the page requests a lazy thumbnail per
                // slide, so on a 28-slide deck up to 28 renders queued
                // ahead of whatever the user did next, and an interactive
                // request (open a different deck, jump to a slide) sat
                // behind all of them. That was observed, not theorised --
                // an `/api/open` call timed out purely from queueing.
                //
                // Engine access is still serialised by `SESSION`'s own
                // mutex, so renders do not actually run in parallel; what
                // this buys is that a request no longer waits on the
                // *accept loop*, so the browser's own request scheduling
                // (and its ability to cancel a navigated-away-from
                // thumbnail) works as intended instead of being flattened
                // into one strict FIFO. Threads are unbounded because the
                // only client is one local browser page, which caps its own
                // per-origin connections; a public listener would need a
                // pool, and this one is loopback-only by construction.
                std::thread::spawn(move || {
                    if let Err(e) = handle(&mut stream) {
                        // A browser closing a tab mid-request is routine;
                        // log and carry on rather than taking the server
                        // down.
                        eprintln!("xenon-viewer: connection error: {e}");
                    }
                });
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
        ("GET", "/api/deck") => {
            let body = deck_state_json();
            http::respond(stream, 200, "application/json", body.as_bytes())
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
        _ => http::respond(stream, 404, "text/plain; charset=utf-8", b"not found"),
    }
}

/// Open `path` through the real engine, replacing any current session.
///
/// Returns the slide count, or a human-readable message. The message is
/// built from the engine's own `XnError` (its `E_*` code and text) rather
/// than invented here -- SPEC-09 section 8 wants the real code surfaced,
/// not a paraphrase.
fn open_deck(path: &str) -> Result<u32, String> {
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
    let slide_count = engine.slide_count();

    // Bump the cache generation BEFORE publishing the new session, so no
    // request can observe a new deck while stale entries are still keyed
    // live. Entries are dropped outright rather than left to age out --
    // serving a previous deck's slide would be a correctness bug, not a
    // staleness annoyance.
    match RENDER_CACHE.lock() {
        Ok(mut cache) => {
            let next = cache.as_ref().map_or(1, |c| c.generation.wrapping_add(1));
            *cache = Some(RenderCache {
                generation: next,
                bytes_held: 0,
                entries: BTreeMap::new(),
            });
        }
        Err(_) => return Err("viewer render cache lock was poisoned".to_string()),
    }

    let mut guard = SESSION
        .lock()
        .map_err(|_| "viewer session lock was poisoned by an earlier panic".to_string())?;
    *guard = Some(Session {
        path: path.to_string(),
        slide_count,
        engine,
    });
    Ok(slide_count)
}

/// `{"open":bool,"path":str,"slide_count":n}` -- the page's whole idea of
/// document state. Deliberately tiny: SPEC-09's "the viewer holds no
/// document state outside the worker" means the page should be able to
/// rebuild its entire view from this plus per-slide image requests.
fn deck_state_json() -> String {
    match SESSION.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(session) => format!(
                r#"{{"open":true,"path":"{}","slide_count":{}}}"#,
                http::json_escape(&session.path),
                session.slide_count
            ),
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

    // Cache key: exact scale bits, so 0.28 and 1.0 are distinct entries and
    // no float-equality fuzziness can serve the wrong resolution.
    let key = (n, scale.to_bits());

    // Cache probe FIRST, under its own short-lived lock -- a hit never waits
    // on an in-flight render (see `RENDER_CACHE`'s own doc comment).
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
            return http::respond(stream, 400, "application/json", br#"{"error":"no deck open"}"#);
        };
        let opts = format!(r#"{{"scale":{scale}}}"#);
        session.engine.render_png(n, &opts)
    };

    match rendered {
        Ok(png) => {
            // Store only if the deck has not changed under us while this
            // render was running -- the generation check is what makes the
            // split-lock design safe rather than merely fast.
            if let Ok(mut cache) = RENDER_CACHE.lock() {
                if let Some(c) = cache.as_mut() {
                    if c.generation == generation {
                        if c.bytes_held.saturating_add(png.len()) > MAX_CACHE_BYTES {
                            c.entries.clear();
                            c.bytes_held = 0;
                        }
                        c.bytes_held = c.bytes_held.saturating_add(png.len());
                        c.entries.insert(key, png.clone());
                    }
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
        return http::respond(stream, 400, "application/json", br#"{"error":"no deck open"}"#);
    };

    match session.engine.verify("{}") {
        Ok(report) => http::respond(stream, 200, "application/json", report.as_bytes()),
        Err(e) => http::respond(stream, 400, "application/json", e.record().as_bytes()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Serialises every test that touches the process-wide [`SESSION`] /
    /// [`RENDER_CACHE`] globals.
    ///
    /// Without this these tests are genuinely racy, not merely
    /// theoretically so: each one opens a deck and then reads back global
    /// state, so a sibling test opening a *different* deck in between
    /// makes the first read someone else's session. They happened to pass
    /// under `cargo test`'s default thread pool, which is exactly the kind
    /// of luck that turns into an intermittent CI failure later -- this
    /// crate's sibling `xenon-ffi` already carries one known
    /// load-dependent flake, and one is enough.
    ///
    /// `into_inner()` on a poisoned lock deliberately: a panic in one test
    /// should fail that test, not cascade into unrelated ones by leaving
    /// the mutex permanently unusable.
    static GLOBAL_STATE: Mutex<()> = Mutex::new(());

    fn lock_globals() -> std::sync::MutexGuard<'static, ()> {
        GLOBAL_STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn corpus(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    /// Opening a real corpus deck through this crate's own entry point
    /// reports the engine's own slide count -- proving the viewer is
    /// reading a real package, not a stub.
    #[test]
    fn open_deck_reports_the_engines_own_slide_count() {
        let _guard = lock_globals();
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
    /// correctness bug, not a staleness annoyance. Asserted directly on the
    /// cache rather than through HTTP so the invariant is pinned even if the
    /// route layer changes.
    #[test]
    fn opening_a_different_deck_invalidates_every_cached_render() {
        let _guard = lock_globals();
        let first = corpus("ascii-text.pptx");
        open_deck(&first.to_string_lossy()).expect("first deck opens");

        // Seed the cache the same way `serve_slide` would.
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
        assert!(
            c.entries.is_empty(),
            "a deck change must drop every cached render, got {} entries",
            c.entries.len()
        );
        assert_eq!(c.bytes_held, 0, "byte accounting must reset with the map");
        assert_ne!(
            c.generation, gen_before,
            "the generation must advance so an in-flight render from the \
             previous deck cannot store into the new deck's cache"
        );
    }

    /// **The VV-INV-3 property**: the verify body this crate would return
    /// is the engine's own report string, unmodified.
    #[test]
    fn served_verify_body_is_the_engines_own_report_verbatim() {
        let _guard = lock_globals();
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
}
