//! The engine's verify: served verbatim, as one call and as a polled job.

use super::*;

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
