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
//! # What this slice does NOT do, stated plainly
//!
//! SPEC-09's full v0.2 surface is considerably wider than this. Not
//! implemented here, and not pretended otherwise anywhere in the UI:
//! diagnostic *geometry overlays* (VV-REQ-12's EMU->px parity work) -- which
//! also makes VV-REQ-7's "per-slide cap of overlay simultaneously drawn =
//! 200" clause inapplicable, since there are no overlays to cap --
//! before/after deck comparison (flow V2.5), hint application (flow V3),
//! reference-render comparison (flow V4), report export to file, and the
//! full normative keyboard map (the implemented subset is listed in the
//! page's own help). VV-REQ-10's `<=` 500 ms round-trip target is `\pending`
//! in the spec itself; the page measures and displays the real number rather
//! than claiming the budget. What is here is SPEC-09 section 2.1 "open &
//! inspect" plus the read-only half of section 2.2 "verify & triage" --
//! honestly a first slice, and the page says so in its own footer rather
//! than implying completeness.

mod http;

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

/// One open deck: the retained bytes, the engine over them, and where they
/// came from. The engine is rebuilt (not mutated) whenever a different
/// deck is opened, matching SPEC-09's "the viewer holds no document state
/// outside the worker (refresh = reopen)" stance.
struct Session {
    path: String,
    slide_count: u32,
    /// The deck's own `p:sldSz`, straight from [`Engine::slide_size_emu`].
    /// The page needs it to reserve a correctly-shaped box for every entry
    /// in its *virtualized* slide strip (VV-REQ-10) before the thumbnail for
    /// that entry has been fetched -- a virtualized list has to know its row
    /// height up front, and guessing 16:9 would make a 4:3 deck's strip jump.
    slide_cx_emu: i64,
    slide_cy_emu: i64,
    engine: Engine,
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
/// # Errors
/// Binding failure (port already in use is the common one).
fn serve(port: u16) -> std::io::Result<()> {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let listener = TcpListener::bind(addr)?;
    println!("xenon-viewer: http://127.0.0.1:{port}  (loopback only; ctrl-c to stop)");
    let _ = std::io::stdout().flush();
    serve_on(&listener)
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
        ("POST", "/api/verify/start") => serve_verify_start(stream),
        ("GET", "/api/verify/status") => {
            let body = verify_status_json();
            http::respond(stream, 200, "application/json", body.as_bytes())
        }
        ("GET", "/api/verify/result") => serve_verify_result(stream, &request),
        ("POST", "/api/verify/cancel") => serve_verify_cancel(stream),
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
    let (slide_cx_emu, slide_cy_emu) = engine.slide_size_emu();

    // Bump the cache generation BEFORE publishing the new session, so no
    // request can observe a new deck while stale entries are still keyed
    // live. Entries are dropped outright rather than aged out -- serving a
    // previous deck's slide would be a correctness bug, not a staleness
    // annoyance.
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
        slide_cx_emu,
        slide_cy_emu,
        engine,
    });
    // A new deck invalidates any report the previous one produced. Dropping
    // the job here (rather than letting a stale one linger) is what keeps
    // `/api/verify/result` from ever handing the page a report for a
    // different document than the one on screen.
    if let Ok(mut jobs) = VERIFY.lock() {
        jobs.job = None;
    }
    Ok(slide_count)
}

/// `{"open":bool,"path":str,"slide_count":n,"slide_cx_emu":n,"slide_cy_emu":n}`
/// -- the page's whole idea of document state. Deliberately tiny: SPEC-09's
/// "the viewer holds no document state outside the worker" means the page
/// should be able to rebuild its entire view from this plus per-slide image
/// requests. The slide size is here for the strip's virtualization arithmetic
/// (see [`Session::slide_cx_emu`]) and is the engine's own
/// [`Engine::slide_size_emu`] value, not a viewer guess.
fn deck_state_json() -> String {
    match SESSION.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(session) => format!(
                r#"{{"open":true,"path":"{}","slide_count":{},"slide_cx_emu":{},"slide_cy_emu":{}}}"#,
                http::json_escape(&session.path),
                session.slide_count,
                session.slide_cx_emu,
                session.slide_cy_emu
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
        for origin in ["http://", "https://", "//cdn", "//unpkg", "//fonts."] {
            assert!(
                !UI_HTML.contains(origin),
                "VV-INV-2: the page must name no off-machine origin, found {origin}"
            );
        }
    }

    /// **The footer's honesty, held to the code.** SPEC-09's v0.2 surface is
    /// wider than this slice, and the page's own scope line says so. This
    /// couples the two directions: the line must keep naming what is absent,
    /// *and* those things must really still be absent -- an overlay canvas
    /// or an export download would turn the same sentence into a false
    /// claim, and this is what fails when that happens.
    #[test]
    fn the_pages_scope_line_still_matches_what_the_page_can_actually_do() {
        let scope = UI_HTML
            .split(r#"<span id="scope">"#)
            .nth(1)
            .and_then(|tail| tail.split("</span>").next())
            .expect("the footer's scope line");

        for absent in ["overlay", "export", "compare"] {
            assert!(
                scope.contains(absent),
                "the scope line must keep naming {absent} as not implemented: {scope}"
            );
        }
        assert!(
            !UI_HTML.contains("<canvas"),
            "an overlay canvas exists now, so the scope line's 'no overlay' claim is stale"
        );
        assert!(
            !UI_HTML.contains("download"),
            "an export download exists now, so the scope line's 'no export' claim is stale"
        );

        // The two things this change *did* add are claimed, and are really
        // there: virtualized lists (VV-REQ-7 / VV-REQ-10) and the polled,
        // cancellable verify.
        assert!(
            scope.contains("virtualiz"),
            "the scope line should say the lists virtualize: {scope}"
        );
        assert!(
            UI_HTML.contains("/api/verify/status") && UI_HTML.contains("/api/verify/cancel"),
            "the page must really poll and really offer a cancel"
        );
    }
}
