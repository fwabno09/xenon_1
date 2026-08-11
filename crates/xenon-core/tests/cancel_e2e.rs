//! End-to-end proof that SPEC-07 API-REQ-24's cancellation epoch changes
//! what a real, long-running operation *does* — not merely that a flag can
//! be toggled.
//!
//! Every test here drives the real entry point
//! (`xenon_core::render::render_all_slides_cancellable`) over a real
//! `.pptx` from `corpus/00_smoke/`, and the cancel handle comes from a real
//! `Engine::open` of those same bytes (`Engine::cancel_handle`, SPEC-07's
//! Rust surface listing). The unit of proof throughout is **how many
//! slides actually got rendered**: the control run produces three real
//! PNGs, and a cancel signalled at a known point produces strictly fewer,
//! plus the catalog's `E_CANCELLED` (API-REQ-25 code 5). A `bool` that
//! flipped while all three slides still rendered would fail every test
//! below.
//!
//! **Why these are deterministic without sleeps or timing assumptions.**
//! `render_all_slides_cancellable` streams each finished slide to a
//! caller-supplied sink before starting the next one, so the sink is a
//! synchronous rendezvous *inside* the operation: cancelling from the sink
//! after slide N means the cancel is issued while the operation is
//! genuinely in flight, and the next poll point is guaranteed to be
//! reached after it. No `sleep`, no spin-wait, no "usually wins the race".
//! `cancel_from_another_thread_mid_operation_stops_the_batch` extends the
//! same trick to a real second thread by joining it inside the sink, so
//! the cross-thread path is proven with the same determinism.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::cancel::{CancelHandle, CancelToken};
use xenon_core::engine::{Blob, Engine};
use xenon_core::render::{
    render_all_slides, render_all_slides_cancellable, BatchRenderError, SlideRenderOutcome,
};

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
}

/// The eight-byte PNG signature — every delivered slide is checked against
/// it so "the sink received an outcome" can never be mistaken for "the
/// sink received a real rendered slide".
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn assert_real_png(outcome: &SlideRenderOutcome) {
    let bytes = outcome
        .result
        .as_ref()
        .unwrap_or_else(|e| panic!("slide {} must render: {e}", outcome.index_1based));
    assert!(
        bytes.len() > 100,
        "slide {} produced only {} bytes",
        outcome.index_1based,
        bytes.len()
    );
    assert_eq!(
        bytes[..8],
        PNG_SIGNATURE,
        "slide {} is not PNG-signed",
        outcome.index_1based
    );
}

fn engine_for(bytes: &[u8]) -> Engine {
    Engine::open(
        &[Blob {
            name: "document",
            bytes,
        }],
        "{}",
    )
    .expect("open real fixture")
}

/// The control: with a token nothing can cancel, the real three-slide deck
/// renders all three slides, in order, as real PNGs. Every cancellation
/// test below is a comparison against this baseline — without it,
/// "cancellation stopped the render" would be unfalsifiable.
#[test]
fn uncancelled_control_renders_every_slide_of_the_real_three_slide_deck() {
    let bytes = corpus_pptx("three-slides.pptx");
    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    render_all_slides_cancellable(&bytes, None, None, false, &CancelToken::never(), &mut |o| {
        received.push(o)
    })
    .expect("an uncancellable batch render must complete");

    assert_eq!(received.len(), 3, "the fixture deck has three slides");
    assert_eq!(
        received.iter().map(|o| o.index_1based).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    for outcome in &received {
        assert_real_png(outcome);
    }
}

/// **The headline proof.** The cancel is signalled from inside the sink
/// immediately after slide 1 arrives — i.e. while the operation is
/// genuinely mid-flight — and the operation stops: slides 2 and 3 are
/// never rendered, and the call returns the catalog's `E_CANCELLED`
/// (code 5) naming the one slide that did complete.
///
/// The handle comes from `Engine::cancel_handle()` on an `Engine` opened
/// over the very same bytes, so this also exercises SPEC-07's Rust surface
/// listing entry point rather than a bare `CancelHandle::new()`.
#[test]
fn cancel_from_the_sink_after_the_first_slide_stops_the_batch_early() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let handle = engine.cancel_handle();
    let token = handle.token();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
        handle.cancel();
    })
    .expect_err("a cancelled batch render must not report success");

    match err {
        BatchRenderError::Cancelled {
            completed_slides,
            error,
        } => {
            assert_eq!(completed_slides, 1);
            assert_eq!(error.code(), 5);
            assert_eq!(error.name(), "E_CANCELLED");
            assert_eq!(error.stage(), "render_all_slides.slide_boundary");
            assert!(error
                .record()
                .contains(r#""details":{"start_epoch":0,"observed_epoch":1}"#));
        }
        BatchRenderError::Setup(e) => panic!("expected a cancellation, got a setup failure: {e}"),
    }

    // The behavior that changed: one slide's worth of work happened
    // instead of three. The control test above proves three is what this
    // deck otherwise produces.
    assert_eq!(received.len(), 1, "slides 2 and 3 must never be rendered");
    assert_eq!(received[0].index_1based, 1);
    assert_real_png(&received[0]);
}

/// The same proof one slide later — the poll point is genuinely *per
/// slide*, not a single check at entry, and `completed_slides` reports the
/// real count rather than a constant. Cancelling after slide 2 renders
/// exactly two slides and stops before slide 3.
#[test]
fn cancel_from_the_sink_after_the_second_slide_renders_exactly_two() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let handle = engine.cancel_handle();
    let token = handle.token();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
        if received.len() == 2 {
            handle.cancel();
        }
    })
    .expect_err("a cancelled batch render must not report success");

    match err {
        BatchRenderError::Cancelled {
            completed_slides,
            error,
        } => {
            assert_eq!(
                completed_slides, 2,
                "the count must track the real slide boundary, not a constant"
            );
            assert_eq!(error.code(), 5);
        }
        BatchRenderError::Setup(e) => panic!("expected a cancellation, got a setup failure: {e}"),
    }
    assert_eq!(received.len(), 2, "slide 3 must never be rendered");
    assert_eq!(
        received.iter().map(|o| o.index_1based).collect::<Vec<_>>(),
        vec![1, 2]
    );
    for outcome in &received {
        assert_real_png(outcome);
    }
}

/// A real second thread signals the cancel while the operation is in
/// flight (the sink runs on the rendering thread and joins the canceller
/// before returning, which removes the race without removing the thread).
/// This is the shape SPEC-07 actually describes — `Engine` is `Send` and
/// `CancelHandle` is "the only `Sync` piece", so a UI thread cancels a
/// worker thread's render.
#[test]
fn cancel_from_another_thread_mid_operation_stops_the_batch() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let handle = engine.cancel_handle();
    let token = handle.token();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
        let from_other_thread = handle.clone();
        std::thread::spawn(move || from_other_thread.cancel())
            .join()
            .expect("the cancelling thread must not panic");
    })
    .expect_err("a cancelled batch render must not report success");

    match err {
        BatchRenderError::Cancelled {
            completed_slides,
            error,
        } => {
            assert_eq!(completed_slides, 1);
            assert_eq!(error.name(), "E_CANCELLED");
        }
        BatchRenderError::Setup(e) => panic!("expected a cancellation, got a setup failure: {e}"),
    }
    assert_eq!(received.len(), 1);
}

/// A cancel that lands after the token snapshot but before the call stops
/// the operation at its very first poll point: **zero** slides are
/// rendered and the sink is never called. (The control test proves the
/// same call renders three slides otherwise.)
#[test]
fn cancel_before_the_call_stops_the_batch_before_any_slide_is_rendered() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let handle = engine.cancel_handle();
    let token = handle.token();
    handle.cancel();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
    })
    .expect_err("an already-cancelled token must stop the render");

    match err {
        BatchRenderError::Cancelled {
            completed_slides,
            error,
        } => {
            assert_eq!(completed_slides, 0);
            assert_eq!(error.code(), 5);
        }
        BatchRenderError::Setup(e) => panic!("expected a cancellation, got a setup failure: {e}"),
    }
    assert!(
        received.is_empty(),
        "no slide may be rendered after the entry poll point observes a cancel"
    );
}

/// API-REQ-24's "idle cancellation is a no-op by construction", proven
/// through the real entry point: three cancels issued *before* the token
/// is snapshotted do not stop anything — the deck still renders all three
/// slides. A flag-based implementation (`AtomicBool`) passes every other
/// test in this file and fails this one, which is exactly why the spec
/// specifies a counter.
#[test]
fn cancels_issued_before_the_token_snapshot_do_not_stop_the_render() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let handle = engine.cancel_handle();
    handle.cancel();
    handle.cancel();
    handle.cancel();
    let token = handle.token();
    assert_eq!(handle.epoch(), 3);

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| received.push(o))
        .expect("idle cancels must not cancel an operation that started afterwards");

    assert_eq!(received.len(), 3);
    for outcome in &received {
        assert_real_png(outcome);
    }
}

/// Two handles from the same `Engine` share one epoch: cancelling through
/// the second one stops a render polling a token taken from the first.
/// (Guards the `Engine::cancel_handle` clone: a version that minted a
/// fresh counter per call would render all three slides here.)
#[test]
fn a_second_handle_from_the_same_engine_cancels_the_first_ones_token() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let first = engine.cancel_handle();
    let second = engine.cancel_handle();
    let token = first.token();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
        second.cancel();
    })
    .expect_err("a cancel through a sibling handle must stop the render");

    assert!(matches!(
        err,
        BatchRenderError::Cancelled {
            completed_slides: 1,
            ..
        }
    ));
    assert_eq!(received.len(), 1);
}

/// A handle from a *different* `Engine` must not stop this render — the
/// epoch is per-engine, not a process-global flag. (Guards against a
/// `static` counter: that implementation passes the sharing test above and
/// fails this one.)
#[test]
fn a_handle_from_another_engine_does_not_cancel_this_render() {
    let bytes = corpus_pptx("three-slides.pptx");
    let engine = engine_for(&bytes);
    let other_bytes = corpus_pptx("one-title.pptx");
    let other_engine = engine_for(&other_bytes);
    let other_handle = other_engine.cancel_handle();
    let token = engine.cancel_handle().token();

    let mut received: Vec<SlideRenderOutcome> = Vec::new();
    render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |o| {
        received.push(o);
        other_handle.cancel();
    })
    .expect("another engine's cancel must not stop this render");

    assert_eq!(received.len(), 3, "all three slides must still render");
}

/// A bare `CancelHandle::new()` (no `Engine` involved) works the same way
/// — the primitive is not secretly engine-coupled.
#[test]
fn a_standalone_cancel_handle_stops_the_batch_too() {
    let bytes = corpus_pptx("three-slides.pptx");
    let handle = CancelHandle::new();
    let token = handle.token();

    let mut count = 0_u32;
    let err = render_all_slides_cancellable(&bytes, None, None, false, &token, &mut |_| {
        count += 1;
        handle.cancel();
    })
    .expect_err("a standalone handle must stop the render");
    assert!(matches!(
        err,
        BatchRenderError::Cancelled {
            completed_slides: 1,
            ..
        }
    ));
    assert_eq!(count, 1);
}

/// The refactor guard: `render_all_slides` (unchanged public API, now
/// implemented on top of the cancellable form with `CancelToken::never()`)
/// still produces byte-identical PNGs in the same order as the streaming
/// path. Cancellation must not have changed what an uncancelled render
/// produces.
#[test]
fn render_all_slides_is_byte_identical_to_the_uncancelled_streaming_path() {
    let bytes = corpus_pptx("three-slides.pptx");

    let collected = render_all_slides(&bytes, None, None, false).expect("batch render");

    let mut streamed: Vec<SlideRenderOutcome> = Vec::new();
    render_all_slides_cancellable(&bytes, None, None, false, &CancelToken::never(), &mut |o| {
        streamed.push(o)
    })
    .expect("streaming batch render");

    assert_eq!(collected.len(), streamed.len());
    assert_eq!(collected.len(), 3);
    for (a, b) in collected.iter().zip(streamed.iter()) {
        assert_eq!(a.index_1based, b.index_1based);
        let a_bytes = a.result.as_ref().expect("slide renders");
        let b_bytes = b.result.as_ref().expect("slide renders");
        assert_eq!(
            a_bytes, b_bytes,
            "slide {} must be byte-identical across both entry points",
            a.index_1based
        );
    }
}

/// Pre-flight failures still happen before any slide is attempted, and are
/// reported as `Setup` (the same `CliRenderError` the non-cancellable
/// wrapper reports) rather than being mistaken for a cancellation — even
/// when the token is already cancelled. Argument validation precedes
/// dispatch (SPEC-07 §"Security, performance": "Every argument validated
/// pre-dispatch").
#[test]
fn a_setup_failure_is_reported_as_setup_not_as_a_cancellation() {
    let bytes = corpus_pptx("three-slides.pptx");
    let handle = CancelHandle::new();
    let token = handle.token();
    handle.cancel();

    let err = render_all_slides_cancellable(
        &bytes,
        Some("not-a-scale"),
        None,
        false,
        &token,
        &mut |_| panic!("no slide may be attempted"),
    )
    .expect_err("an invalid scale must fail");
    assert!(
        matches!(err, BatchRenderError::Setup(_)),
        "invalid scale must be a Setup failure, got {err}"
    );
}
