//! The engine's verify, run and reported (VV-INV-3: the report is the
//! engine's own bytes, verbatim).
//!
//! # The polled verify job
//!
//! `Engine::verify` on a real deck is a tens-of-seconds call. Served
//! synchronously it gives a browser one blocked request and nothing else --
//! no way for the page (or the user) to distinguish "still working" from
//! "wedged". The four `/api/verify/*` endpoints here run the *same call* on
//! a worker thread and expose its liveness, without touching the bytes it
//! produces.

use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Instant;

use xenon_core::cancel::CancelHandle;

use crate::http;
use crate::session::SESSION;

/// What a finished verify job produced.
///
/// The first two variants hold **engine bytes verbatim** and are the only
/// ones `/api/verify/result` ever forwards as a payload:
/// [`VerifyOutcome::EngineReport`] is the exact `String` [`Engine::verify`](xenon_core::engine::Engine::verify)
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
pub(crate) struct VerifyJob {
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
pub(crate) struct VerifyJobs {
    next_id: u64,
    pub(crate) job: Option<VerifyJob>,
}

/// See [`SESSION`] for the lock-order rule this participates in.
pub(crate) static VERIFY: Mutex<VerifyJobs> = Mutex::new(VerifyJobs {
    next_id: 1,
    job: None,
});

/// `Duration` -> whole milliseconds, saturating. `as_millis` is `u128`;
/// this crate's lints deny `unwrap`, and a viewer that panicked on a
/// 584-million-year verify would be a strange thing to ship.
fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// `GET /api/verify` -> **[`Engine::verify`](xenon_core::engine::Engine::verify)'s canonical JSON, byte-for-byte**.
///
/// This is VV-INV-3's enforcement surface. The viewer does not parse,
/// re-score, re-order, summarize, or drop anything from the report before
/// sending it; the page's own severity filter operates on the whole report
/// client-side, and any future export path must send these same bytes.
pub(crate) fn serve_verify(stream: &mut TcpStream) -> std::io::Result<()> {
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

/// `POST /api/verify/start` -> `{"job":n,"state":"running","elapsed_ms":m}`.
///
/// Idempotent while a job is in flight: a second press returns the running
/// job rather than queuing a second `Engine::verify` behind the first.
pub(crate) fn serve_verify_start(stream: &mut TcpStream) -> std::io::Result<()> {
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
pub(crate) fn verify_status_json() -> String {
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

/// `GET /api/verify/result[?job=n]` -> **[`Engine::verify`](xenon_core::engine::Engine::verify)'s own JSON,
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
pub(crate) fn serve_verify_result(
    stream: &mut TcpStream,
    request: &http::Request,
) -> std::io::Result<()> {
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
pub(crate) fn serve_verify_cancel(stream: &mut TcpStream) -> std::io::Result<()> {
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
