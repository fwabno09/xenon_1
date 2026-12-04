//! The HTTP surface: the loopback listener, the accept loop and the table
//! of routes.
//!
//! Nothing here knows what a presentation is. A request is read
//! ([`http::read_request`]), matched against the table in [`handle`], and
//! handed to the module that owns that part of the application: the open
//! document ([`crate::session`]), pictures of it ([`crate::render`]), the
//! verify job ([`crate::verify_job`]), finding files ([`crate::files`]),
//! reading and changing the document ([`crate::document`]), saving
//! ([`crate::save`], [`crate::rename`]), the file's earlier versions
//! ([`crate::version_routes`]) and themes ([`crate::themes`]).
//! The page itself is the GUI crate's ([`xenon_ui`]); this module serves
//! its bytes and knows nothing of how it is built.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::document::{serve_edit, serve_model, serve_proof, serve_shapes, serve_slides};
use crate::files::{
    serve_browse, serve_recent_clear, serve_recent_list, serve_recent_remove, serve_recent_thumb,
};
use crate::lift::{serve_lift, serve_lift_png, serve_preview};
use crate::rename::serve_rename;
use crate::render::{serve_picture_whole, serve_slide};
use crate::save::{serve_save, serve_save_bytes, serve_save_here, serve_save_to};
use crate::session::{close_session, deck_state_json, open_blank_deck, open_deck};
use crate::themes::{serve_theme_preview, themes_json};
use crate::verify_job::{
    serve_verify, serve_verify_cancel, serve_verify_result, serve_verify_start, verify_status_json,
};
use crate::version_routes::{
    serve_version_copy, serve_version_done, serve_version_info, serve_version_restore,
    serve_version_slide, serve_versions,
};
use crate::{http, proof};

/// The page, compiled in. It is the GUI crate's ([`xenon_ui`]): this
/// binary serves it and knows nothing of how it is built. Compiling it in,
/// rather than serving it from disk, keeps `xenon-viewer` a single
/// self-contained artifact, which is also what VV-INV-2's "loads no
/// external resource" posture wants.
pub(crate) const UI_HTML: &str = xenon_ui::PAGE;

/// The tab icon, the GUI crate's as well. Served from this loopback
/// listener rather than inlined into the page (see
/// [`xenon_ui::FAVICON_SVG`] for why).
const FAVICON_SVG: &str = xenon_ui::FAVICON_SVG;

/// Live connection threads, so the accept loop can refuse rather than spawn
/// without bound. Loopback-only means the realistic peer is one browser
/// (six-ish connections), so this cap is a backstop against a runaway local
/// client, not a load-shedding policy.
static LIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

const MAX_LIVE_CONNECTIONS: usize = 64;

/// Bind loopback and serve until the process is killed.
///
/// **VV-INV-2 is enforced here, in one line**: [`Ipv4Addr::LOCALHOST`],
/// never `UNSPECIFIED`/`0.0.0.0`. A viewer that bound all interfaces would
/// expose a stranger's deck-rendering surface to the local network, which
/// is exactly the posture SPEC-09's security section forbids.
///
/// # Errors
/// Binding failure (port already in use is the common one).
pub(crate) fn serve(port: u16, open_browser: bool) -> std::io::Result<()> {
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
/// thread; the engine itself is still serialized by [`SESSION`](crate::session::SESSION), so slide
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
pub(crate) fn serve_on(listener: &TcpListener) -> std::io::Result<()> {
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
    let body_text = || String::from_utf8_lossy(&request.body);

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => http::respond(stream, 200, "text/html; charset=utf-8", UI_HTML.as_bytes()),
        ("GET", "/favicon.svg") => {
            http::respond(stream, 200, "image/svg+xml", FAVICON_SVG.as_bytes())
        }
        ("GET", "/api/about") => serve_about(stream),
        ("GET", "/api/deck") => respond_json(stream, 200, &deck_state_json()),
        ("POST", "/api/close") => serve_deck_change(stream, close_session(), 500),
        ("POST", "/api/new") => serve_deck_change(stream, open_blank_deck().map(drop), 500),
        ("POST", "/api/open") => {
            serve_deck_change(stream, open_deck(body_text().trim()).map(drop), 400)
        }
        ("GET", "/api/slide") => serve_slide(stream, &request),
        ("GET", "/api/verify") => serve_verify(stream),
        ("POST", "/api/verify/start") => serve_verify_start(stream),
        ("GET", "/api/verify/status") => respond_json(stream, 200, &verify_status_json()),
        ("GET", "/api/verify/result") => serve_verify_result(stream, &request),
        ("POST", "/api/verify/cancel") => serve_verify_cancel(stream),
        ("GET", "/api/browse") => serve_browse(stream, &request),
        ("GET", "/api/recent") => serve_recent_list(stream),
        ("GET", "/api/recent/thumb") => serve_recent_thumb(stream, &request),
        ("POST", "/api/recent/remove") => serve_recent_remove(stream, &request),
        ("POST", "/api/recent/clear") => serve_recent_clear(stream),
        ("GET", "/api/model") => serve_model(stream, &request),
        ("GET", "/api/shapes") => serve_shapes(stream, &request),
        ("GET", "/api/slides") => serve_slides(stream),
        ("GET", "/api/picture/whole") => serve_picture_whole(stream, &request),
        ("GET", "/api/lift") => serve_lift(stream, &request),
        ("GET", "/api/lift/png") => serve_lift_png(stream, &request),
        ("POST", "/api/preview") => serve_preview(stream, &request),
        ("GET", "/api/themes") => respond_json(stream, 200, &themes_json()),
        ("GET", "/api/theme/preview") => serve_theme_preview(stream, &request),
        ("GET", "/api/proof") => serve_proof(stream, &request),
        ("POST", "/api/proof/text") => respond_json(stream, 200, &proof::text_json(&body_text())),
        ("POST", "/api/proof/suggest") => {
            respond_json(stream, 200, &proof::suggest_json(&body_text()))
        }
        ("POST", "/api/edit") => serve_edit(stream, &request),
        ("POST", "/api/save") => serve_save(stream),
        ("GET", "/api/save/bytes") => serve_save_bytes(stream, &request),
        ("POST", "/api/save/to") => serve_save_to(stream, &request),
        ("POST", "/api/save/here") => serve_save_here(stream, &request),
        ("POST", "/api/rename") => serve_rename(stream, &request),
        ("GET", "/api/versions") => serve_versions(stream),
        ("GET", "/api/version") => serve_version_info(stream, &request),
        ("GET", "/api/version/slide") => serve_version_slide(stream, &request),
        ("POST", "/api/version/restore") => serve_version_restore(stream, &request),
        ("POST", "/api/version/copy") => serve_version_copy(stream, &request),
        ("POST", "/api/version/done") => serve_version_done(stream),
        _ => http::respond(stream, 404, "text/plain; charset=utf-8", b"not found"),
    }
}

/// A JSON body with `status`.
fn respond_json(stream: &mut TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    http::respond(stream, status, "application/json", body.as_bytes())
}

/// `GET /api/about` -> this build's name, version and licence. Read from
/// the build itself, so the page can never show a version other than the
/// binary that is answering.
fn serve_about(stream: &mut TcpStream) -> std::io::Result<()> {
    let body = format!(
        r#"{{"name":"Xenon Viewer","version":"{}","license":"{}"}}"#,
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_LICENSE")
    );
    respond_json(stream, 200, &body)
}

/// Answer a request that changed which deck is open (`/api/open`,
/// `/api/new`, `/api/close`): the deck state as it now is, or the reason
/// it could not be done, with `failed` as the status.
fn serve_deck_change(
    stream: &mut TcpStream,
    changed: Result<(), String>,
    failed: u16,
) -> std::io::Result<()> {
    match changed {
        Ok(()) => respond_json(stream, 200, &deck_state_json()),
        Err(message) => {
            let body = format!(r#"{{"error":"{}"}}"#, http::json_escape(&message));
            respond_json(stream, failed, &body)
        }
    }
}
