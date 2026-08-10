//! SPEC-07 API-REQ-24 (cancellation) end-to-end, against real `.pptx`
//! bytes from `corpus/00_smoke/` through the real public entry points --
//! `xenon_core::render::render_all_slides` (the whole-deck rasterizer
//! behind `xenon render --all`), `xenon_core::verify::verify_document`, and
//! `xenon_core::engine::Engine::verify` / `Engine::cancel_handle`.
//!
//! **What these tests are for.** The primitive's own semantics (epoch
//! inequality, the absorbed idle cancel, the cross-thread cancel) are
//! proven deterministically in `xenon_core::cancel`'s own unit tests. What
//! *this* file proves is that the wiring changed real behavior: the same
//! call, on the same real three-slide deck, either produces three real PNG
//! buffers or -- with a tripped token -- produces the frozen-catalog
//! `E_CANCELLED` and no bytes at all; and that the poll points are genuinely
//! *inside* the per-slide loop rather than a single check at the door
//! (asserted by a poll count that scales with the deck, not by a boolean).
//!
//! **What is deliberately NOT tested here, and why.** There is no test that
//! cancels a deck-wide run from a second thread *while it is running* and
//! asserts it stopped after slide K. API-REQ-24's cancellation is
//! poll-based and the engine never blocks, so the instant at which a
//! concurrent `cancel()` lands relative to the loop's next poll is decided
//! by the OS scheduler -- any assertion about *which* poll trips would be a
//! race, and an assertion loose enough to be race-free ("Ok or cancelled")
//! would pass even with the wiring deleted. The property is instead
//! established by composition: `cancel.rs`'s
//! `a_cancel_landing_between_two_polls_trips_the_second_one` proves a
//! cancel arriving between two polls trips the next one, and
//! `render_all_slides_polls_the_cancel_token_once_per_slide` below proves
//! there is a poll between every pair of slides.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::cancel::CancelHandle;
use xenon_core::engine::{Blob, Engine};
use xenon_core::render::{render_all_slides, CliRenderError};
use xenon_core::verify::verify_document;

const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn corpus_pptx(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {path:?}: {e}"))
}

// ==================== render_all_slides (the deck-wide rasterizer) =========

/// The uncancelled baseline this file's cancellation tests are measured
/// against: a real three-slide deck really does render three real PNGs.
/// Without this, "cancelled produced nothing" would be unfalsifiable.
#[test]
fn render_all_slides_renders_every_slide_when_the_token_is_never_cancelled() {
    let deck = corpus_pptx("three-slides.pptx");
    let cancel = CancelHandle::new();
    let token = cancel.token();

    let outcomes = render_all_slides(&deck, None, None, false, &token)
        .expect("an uncancelled whole-deck render must succeed");

    assert_eq!(outcomes.len(), 3, "three-slides.pptx has three slides");
    for outcome in &outcomes {
        let bytes = outcome
            .result
            .as_ref()
            .unwrap_or_else(|e| panic!("slide {} must render: {e}", outcome.index_1based));
        assert!(
            bytes.starts_with(PNG_SIGNATURE),
            "slide {} must be a real PNG",
            outcome.index_1based
        );
        assert!(
            bytes.len() > 100,
            "slide {} PNG is implausibly small ({} bytes)",
            outcome.index_1based,
            bytes.len()
        );
    }
}

/// The behavior change, stated as behavior: the *same* call on the *same*
/// deck that produced three PNGs above produces the frozen-catalog
/// `E_CANCELLED` (code 5) and no PNG bytes at all once the token has been
/// tripped. The `polls()` assertion pins *where* it stopped -- at the very
/// first poll point, before `Package::open` -- so this cannot be satisfied
/// by a run that rendered everything and then reported cancellation at the
/// end.
#[test]
fn render_all_slides_returns_e_cancelled_and_produces_no_png_when_the_token_is_tripped() {
    let deck = corpus_pptx("three-slides.pptx");
    let cancel = CancelHandle::new();
    let token = cancel.token();
    // Ordering matters and is the whole point: the snapshot is taken
    // first, so this cancel is the "arrived after the operation started"
    // case, not the absorbed idle case.
    cancel.cancel();

    let err = render_all_slides(&deck, None, None, false, &token)
        .expect_err("a tripped token must stop the whole-deck render");

    match err {
        CliRenderError::Cancelled(e) => {
            assert_eq!(e.code(), 5, "the frozen catalog's E_CANCELLED");
            assert_eq!(e.name(), "E_CANCELLED");
            assert_eq!(
                e.stage(),
                "render_all.open",
                "must stop at the first poll point, before the package is opened"
            );
        }
        other => panic!("expected CliRenderError::Cancelled, got {other}"),
    }
    assert_eq!(
        token.polls(),
        1,
        "exactly one poll should have run before the operation gave up"
    );
}

/// Poll DENSITY, not poll presence (API-REQ-24: "at least once per part
/// parsed ... no stage may run >50 ms between polls"). A single check at
/// the door would give the same count for both decks; the count must scale
/// with the number of slides, and the delta must be exactly the slide-count
/// delta.
#[test]
fn render_all_slides_polls_the_cancel_token_once_per_slide() {
    let three = corpus_pptx("three-slides.pptx");
    let one = corpus_pptx("one-title.pptx");

    let cancel = CancelHandle::new();
    let three_token = cancel.token();
    let three_outcomes =
        render_all_slides(&three, None, None, false, &three_token).expect("three-slide deck");

    let one_token = cancel.token();
    let one_outcomes =
        render_all_slides(&one, None, None, false, &one_token).expect("one-slide deck");

    assert_eq!(three_outcomes.len(), 3);
    assert_eq!(one_outcomes.len(), 1);
    // 1 poll before Package::open + 1 poll before each slide.
    assert_eq!(
        three_token.polls(),
        4,
        "open + one poll per slide, for three slides"
    );
    assert_eq!(
        one_token.polls(),
        2,
        "open + one poll per slide, for one slide"
    );
    assert_eq!(
        three_token.polls() - one_token.polls(),
        (three_outcomes.len() - one_outcomes.len()) as u64,
        "the extra polls must be exactly the extra slides -- a poll that \
         lives outside the loop would make this delta zero"
    );
}

// ==================== verify_document (the deck-wide checker) ==============

/// `verify_document`'s uncancelled baseline: a real report for all three
/// slides.
#[test]
fn verify_document_reports_every_slide_when_the_token_is_never_cancelled() {
    let deck = corpus_pptx("three-slides.pptx");
    let cancel = CancelHandle::new();
    let token = cancel.token();

    let report = verify_document(&deck, &token).expect("an uncancelled verify must succeed");
    assert_eq!(report.document.slide_count, 3);
}

/// The same call with a tripped token returns the frozen-catalog
/// `E_CANCELLED` directly (`verify_document` already speaks `XnError`, so
/// no wrapper variant is involved) and assembles **no** report -- a
/// cancelled run can never be mistaken for a clean one.
#[test]
fn verify_document_returns_e_cancelled_and_no_report_when_the_token_is_tripped() {
    let deck = corpus_pptx("three-slides.pptx");
    let cancel = CancelHandle::new();
    let token = cancel.token();
    cancel.cancel();

    let err = verify_document(&deck, &token).expect_err("a tripped token must stop verify");
    assert_eq!(err.code(), 5);
    assert_eq!(err.name(), "E_CANCELLED");
    assert_eq!(err.stage(), "verify.open");
    assert_eq!(token.polls(), 1);
}

/// Same density property as the render loop: API-REQ-24's "at least once
/// per part parsed" is a per-slide poll inside `verify_document`'s loop,
/// not a single entry check.
#[test]
fn verify_document_polls_the_cancel_token_once_per_slide() {
    let three = corpus_pptx("three-slides.pptx");
    let one = corpus_pptx("one-title.pptx");
    let cancel = CancelHandle::new();

    let three_token = cancel.token();
    let three_report = verify_document(&three, &three_token).expect("three-slide deck");
    let one_token = cancel.token();
    let one_report = verify_document(&one, &one_token).expect("one-slide deck");

    assert_eq!(three_report.document.slide_count, 3);
    assert_eq!(one_report.document.slide_count, 1);
    assert_eq!(three_token.polls(), 4, "open + one poll per slide");
    assert_eq!(one_token.polls(), 2, "open + one poll per slide");
}

// ==================== Engine (the public handle surface) ==================

fn open_engine(fixture: &str) -> Engine {
    let bytes = corpus_pptx(fixture);
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real corpus fixture")
}

/// `Engine::verify` is a real operation over the retained document bytes,
/// not a stub: the report it returns is the SPEC-06 report for all three
/// slides.
#[test]
fn engine_verify_returns_a_real_report_for_the_whole_deck() {
    let mut engine = open_engine("three-slides.pptx");
    let json = engine
        .verify(r#"{"raster":false}"#)
        .expect("verify a real, well-formed deck");
    assert!(
        json.contains(r#""slide_count":3"#),
        "report must cover all three slides: {json}"
    );
    // API-REQ-2 / DX-REQ-19: the perceptual oracle is reported not_run,
    // never zeroed.
    assert!(
        json.contains(r#""not_run""#),
        "the unimplemented oracles must be reported not_run: {json}"
    );
}

/// API-REQ-24's "idle cancellation is a no-op by construction", proven at
/// the public surface rather than only on the primitive: cancelling through
/// `Engine::cancel_handle()` while nothing is running must NOT poison the
/// next operation. A sticky-flag implementation would fail this, and it is
/// the single most likely way for a cancellation feature to break an
/// engine that is otherwise working.
#[test]
fn engine_cancel_while_idle_does_not_poison_the_next_verify() {
    let mut engine = open_engine("three-slides.pptx");
    let handle = engine.cancel_handle();
    handle.cancel();
    handle.cancel();

    let json = engine
        .verify("{}")
        .expect("an idle cancellation must not cancel the NEXT operation");
    assert!(json.contains(r#""slide_count":3"#));

    // ... and it still does not, on the operation after that.
    let json2 = engine.verify("{}").expect("still not poisoned");
    assert_eq!(json, json2, "verify must be deterministic across calls");
}

/// The handle really is shared with the engine (a clone that moved to
/// another thread and back bumps the *same* epoch the engine will
/// snapshot against), and the engine keeps working after it. Deterministic:
/// the cancelling thread is joined before `verify` is ever called, so this
/// asserts the absorbed-idle direction across a real thread boundary --
/// see this file's own header for why the *other* direction (a cancel
/// landing mid-run) is deliberately not asserted here.
#[test]
fn engine_cancel_handle_shares_one_epoch_across_threads() {
    let mut engine = open_engine("three-slides.pptx");
    let handle = engine.cancel_handle();
    let remote = handle.clone();
    std::thread::spawn(move || {
        remote.cancel();
    })
    .join()
    .expect("cancelling thread must not panic");

    assert_eq!(
        handle.epoch(),
        1,
        "the engine-side handle must observe the remote clone's bump"
    );
    engine
        .verify("{}")
        .expect("a cancel that predates the operation must be absorbed");
}
