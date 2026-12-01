//! SPEC-07 API-REQ-24 / App L C.1 item 4 / C.6.8: `xn_close` (`registry::
//! release`) on a `BUSY` slot cancels it and waits, bounded by the 50 ms
//! poll interval, for `BUSY` to clear -- instead of the old immediate
//! `E_BUSY` this crate's history records (see `registry.rs`'s own module
//! doc comment and `abi::xn_close`'s doc comment for the before/after).
//!
//! **Why `registry::release` directly and not the `xn_*` C ABI.** Same
//! rationale `tests/poisoned_slot.rs`'s own module doc comment gives for
//! testing `registry::with_engine` directly: the property under test here
//! is internal registry timing (does the wait loop actually wait, and does
//! it actually stop waiting at the bound?), and none of the real `Engine`
//! methods reachable through the C ABI gives a test a *controlled* BUSY
//! duration to race against -- `xn_render_png`/`xn_verify`/etc. either run
//! to completion in an unpredictable, fixture-dependent amount of time, or
//! (render, today) never observe cancellation at all. Driving
//! `registry::with_engine` directly with a synthetic `body` that sleeps a
//! chosen, exact duration is what turns "prove a bounded wait exists" from
//! a timing-fragile race into a deterministic test -- `registry::release`
//! is exactly what `abi::xn_close` calls, with no logic of its own in
//! between (`abi.rs`: `match registry::release(h) { Ok(()) => XN_OK, Err(c)
//! => c }`), so this exercises the real production code path, not a
//! Rust-shaped shadow of it.
//!
//! **Why a `started` signal and not a fixed sleep before racing `release`.**
//! An earlier version of this file used `!worker.is_finished()` after a
//! fixed sleep as its only proof the slot was genuinely `BUSY` before
//! calling `release`. That is NOT sufficient: `is_finished()` is false for
//! a thread that has been spawned but not yet scheduled by the OS just as
//! much as for one that is truly inside the busy body, and on a heavily
//! loaded machine (many concurrent `cargo build`/`test` processes sharing
//! one box) thread-spawn scheduling latency can exceed a "generous" fixed
//! sleep. This was caught for real, not hypothetically: the very first
//! sabotage run of this file (reverting `registry::release` to its
//! pre-bounded-wait shape, see each test's own doc comment for the exact
//! quoted output) showed the timeout-path test getting `Ok(())` after
//! 111.8 microseconds instead of the expected immediate `E_BUSY` --
//! because the racing `release` call won the CAS on the still-`IDLE` slot
//! before the worker thread had even been scheduled once. The fix below
//! has the synthetic `body` flip an `AtomicBool` as its very FIRST action,
//! before it sleeps -- since `body` only ever runs after `with_engine`'s
//! own `IDLE`-to-`BUSY` compare-exchange has already succeeded, observing
//! that flag `true` is a deterministic proof the slot is `BUSY` at that
//! instant, with no timing guess involved at all.
//!
//! **Why two `#[test]`s in one file.** Unlike `tests/handle_lifecycle.rs`
//! (which must be alone in its binary because its assertions depend on
//! *which* slot and generation a handle carries), neither test below
//! inspects slot identity or generation -- each opens its own fresh handle
//! via `registry::allocate` and only ever looks at that handle's own
//! `release` outcome and elapsed time, so two tests racing each other for
//! *different* slots in the same 256-slot table is fine, same as
//! `tests/cancel.rs` and `tests/cancel_verify_serialize.rs` already do.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use xenon_core::engine::{Blob, Engine};
use xenon_core::error::XnCode;
use xenon_ffi::registry::{self, BodyOutcome};

/// App L C.1's 50 ms poll-interval invariant, restated here as the bound
/// this file's assertions check against -- kept as a separate literal
/// (rather than imported) because `registry::CLOSE_POLL_BOUND` is not
/// `pub`: this file exercises the bound the same way an external, real
/// caller of `xn_close` would -- by observing behavior, not by reading the
/// implementation's own constant back at itself.
const POLL_BOUND: Duration = Duration::from_millis(50);

/// Generous slack added on top of [`POLL_BOUND`] for the upper-bound
/// assertions below, to absorb real OS scheduling jitter (thread spawn
/// latency, the test process itself being descheduled) without making this
/// file flaky on a loaded CI machine. Still small enough that a regression
/// back to "wait unboundedly" (which would take the full, much longer
/// `HOLD_MS_LONG` hold) is caught with room to spare.
const SCHEDULING_SLACK: Duration = Duration::from_millis(250);

/// How long [`wait_until_started`] is willing to wait for the worker's
/// `started` flag before giving up and failing the test outright (as
/// opposed to silently racing ahead the way the fixed-sleep predecessor of
/// this mechanism did -- see this file's own module doc comment). Minutes,
/// not milliseconds: this is a "the thread scheduler is completely
/// starved" backstop, not a real timing bound on anything this file
/// measures.
const STARTED_WAIT_BOUND: Duration = Duration::from_secs(30);

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

/// A fresh, real `Engine` (not a mock) over the smallest real fixture --
/// same one-shape/no-shape fixture `tests/cancel.rs`'s busy-slot test uses,
/// for the same reason: this file's tests only need a slot to hold `BUSY`
/// for a controlled duration, not any particular document content.
fn open_minimal_engine() -> Engine {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read minimal.pptx fixture");
    let blob = Blob {
        name: "document",
        bytes: &bytes,
    };
    Engine::open(&[blob], "{}").expect("Engine::open must succeed on a real fixture")
}

/// Occupy `handle`'s slot with `BUSY` for `hold` by running a synthetic
/// `body` that flips `started` (its very first action, before anything
/// else) and then does nothing but sleep -- deliberately NOT reading any
/// cancel token, so this thread's hold duration is entirely under this
/// test's control and independent of whatever cancellation wiring the
/// engine itself does or does not have on any real call path. This is
/// exactly the gap `registry::release`'s new wait loop has to handle for
/// an operation that "polls nothing" (see that function's own doc comment):
/// the slot's `BUSY` only ever clears here because the sleep elapses, never
/// because anything noticed the cancel epoch move.
///
/// `body` flips `started` from INSIDE the closure `with_engine` invokes
/// only after its own `IDLE`-to-`BUSY` compare-exchange has already
/// succeeded (see `registry::with_engine`'s own source: `body(engine)` is
/// called only in the `Ok(_)` arm of that CAS) -- so a caller that observes
/// `started == true` has a structural guarantee the slot is `BUSY` at that
/// instant, not a timing-based guess.
fn hold_busy_for(
    handle: registry::XnHandle,
    hold: Duration,
) -> (std::thread::JoinHandle<Result<(), i32>>, Arc<AtomicBool>) {
    let started = Arc::new(AtomicBool::new(false));
    let started_for_body = Arc::clone(&started);
    let worker = std::thread::spawn(move || {
        registry::with_engine(handle, "close_busy_wait_test", move |_engine| {
            started_for_body.store(true, Ordering::SeqCst);
            std::thread::sleep(hold);
            BodyOutcome::Ok
        })
    });
    (worker, started)
}

/// Block (bounded by [`STARTED_WAIT_BOUND`]) until `started` is observed
/// `true`. See this file's own module doc comment for why this replaces a
/// fixed pre-sleep: it is the deterministic half of proving the slot is
/// genuinely `BUSY` before the test races `release` against it.
fn wait_until_started(started: &AtomicBool) {
    let deadline = Instant::now() + STARTED_WAIT_BOUND;
    while !started.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < deadline,
            "worker thread never reached the busy body within {STARTED_WAIT_BOUND:?} -- \
             the thread scheduler appears completely starved"
        );
        std::thread::yield_now();
    }
}

/// **The success path.** A slot held `BUSY` for less than the poll bound
/// must have `release` actually wait for it (not report `E_BUSY` on the
/// spot) and then succeed once it clears, in real elapsed time bounded
/// above by the poll bound (plus scheduling slack) and bounded below by
/// something close to the remaining hold -- proving this was a genuine
/// wait, not a lucky instantaneous CAS.
///
/// **Proven load-bearing by sabotage-then-revert.** Temporarily reverting
/// `registry::release` to its pre-bounded-wait shape (`fetch_update(...).
/// map_err(|_| XnCode::Busy.as_i32())?`, no cancel bump, no loop) makes
/// this test's `result` assertion fail for real, actually observed:
/// ```text
/// assertion `left == right` failed: release on a slot that clears within
/// the poll bound must succeed (got Err(12) after waiting 34.9µs)
///   left: Err(12)
///  right: Ok(())
/// ```
/// -- `E_BUSY` (12) instead of success, in 34.9 MICROseconds instead of a
/// real wait, because the slot is genuinely `BUSY` (proven by `started`,
/// not merely about to be) at the moment `release` is called. Reverted,
/// green again.
/// **Why a bounded setup-retry loop (added after a real flake, not
/// hypothetically).** `started == true` proves the slot was `BUSY` at the
/// instant it was observed -- but nothing can prove it is STILL `BUSY` at
/// the instant `release` executes, because the main thread can be
/// descheduled between those two points for longer than the entire
/// `HOLD_MS_SHORT` window. Observed for real on this shared build machine
/// (six concurrent agent builds): the `!worker.is_finished()` guard below
/// tripped in a full-workspace run, then the identical test passed clean
/// on re-run. When that happens the ATTEMPT is unprovable, not the code
/// wrong, so the honest response is to set up again -- each retry uses a
/// fresh engine/handle, only an attempt whose precondition genuinely held
/// gets asserted on, and [`MAX_SETUP_ATTEMPTS`] failures in a row still
/// fail loudly (a machine THAT starved cannot prove anything either way).
/// Detection power is not weakened: the sabotage shape quoted above
/// returns `Err(12)` on the FIRST valid attempt (retry only triggers on a
/// fast-`Ok`, never on an error), and a fast-`Ok` against a genuinely
/// still-`BUSY` slot is structurally impossible (`Ok` requires winning the
/// CAS `BUSY` excludes), so a fast-`Ok` really does mean "the slot had
/// already cleared", i.e. a failed setup, not a passed wait.
#[test]
fn release_on_a_busy_slot_that_clears_within_the_bound_waits_then_succeeds() {
    const HOLD_MS_SHORT: u64 = 35; // comfortably under the 50 ms bound
    const MAX_SETUP_ATTEMPTS: u32 = 5;

    let mut attempt = 0;
    let (result, elapsed) = loop {
        attempt += 1;
        assert!(
            attempt <= MAX_SETUP_ATTEMPTS,
            "scheduler too starved to keep a {HOLD_MS_SHORT} ms hold alive across \
             {MAX_SETUP_ATTEMPTS} consecutive setup attempts -- nothing can be proven \
             about the wait path on this machine right now"
        );
        let engine = open_minimal_engine();
        let handle = registry::allocate(engine).expect("allocate must succeed on a fresh slot");

        let (worker, started) = hold_busy_for(handle, Duration::from_millis(HOLD_MS_SHORT));
        wait_until_started(&started);
        if worker.is_finished() {
            // Setup race, symptom one: the scheduler consumed the whole
            // hold window between `started` and here, so racing `release`
            // against this slot proves nothing -- it is already IDLE.
            // Deterministic cleanup (worker joined first, no timing left),
            // then a fresh attempt.
            worker
                .join()
                .expect("worker thread must not panic")
                .expect("the synthetic busy body must report success");
            assert_eq!(
                registry::release(handle),
                Ok(()),
                "cleanup release of an idle slot must succeed"
            );
            continue;
        }

        let start = Instant::now();
        let result = registry::release(handle);
        let elapsed = start.elapsed();

        let body_result = worker.join().expect("worker thread must not panic");
        assert_eq!(
            body_result,
            Ok(()),
            "the synthetic busy body must report success"
        );

        if result == Ok(()) && elapsed < Duration::from_millis(1) {
            // Setup race, symptom two (the residual micro-window): the
            // guard above passed, but the worker drained the rest of the
            // hold before `release` executed, so `release` correctly found
            // an IDLE slot and won its CAS instantly. Correct behavior,
            // failed setup -- see this test's own doc comment for why this
            // cannot mask a real regression. Fresh attempt.
            continue;
        }
        break (result, elapsed);
    };

    assert_eq!(
        result,
        Ok(()),
        "release on a slot that clears within the poll bound must succeed \
         (got {result:?} after waiting {elapsed:?})"
    );
    assert!(
        elapsed <= POLL_BOUND + SCHEDULING_SLACK,
        "release must not wait meaningfully longer than the {POLL_BOUND:?} poll bound; \
         waited {elapsed:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(1),
        "release returned suspiciously fast ({elapsed:?}) for a slot that was still \
         genuinely BUSY (proven via `started`) into a {HOLD_MS_SHORT} ms hold -- this \
         would mean no real wait happened at all"
    );
}

/// **The timeout path.** A slot held `BUSY` for far longer than the poll
/// bound (by a synthetic body that, like `render_png`/`compile_timeline`/
/// `apply_transaction` today, never looks at its cancel token -- see
/// `xenon_core::cancel`'s own module doc comment) must make `release` give
/// up once the bound is exceeded and report `E_BUSY`, in real elapsed time
/// bounded above by the poll bound plus scheduling slack -- proving the
/// wait is genuinely *bounded* and not "wait for the operation to finish
/// no matter how long that takes" (which this test's `HOLD_MS_LONG`
/// deliberately makes 3x longer than `POLL_BOUND + SCHEDULING_SLACK`, so a
/// regression to unbounded waiting is caught with room to spare, not by a
/// hair).
///
/// **Proven load-bearing by sabotage-then-revert.** The very same
/// `registry::release` revert described in the sibling test's doc comment
/// makes this test fail for real too, though on a DIFFERENT assertion --
/// with the slot genuinely `BUSY` (again proven by `started`), the
/// sabotaged single `fetch_update` still correctly reports `E_BUSY`
/// (there is no other outcome it can report against a busy slot), so the
/// `result` assertion actually passes; what fails is the elapsed-time
/// LOWER bound, actually observed:
/// ```text
/// thread '...times_out_with_e_busy' panicked at .../close_busy_wait.rs:...:
/// release returned too fast (3.1µs) to have genuinely waited out the
/// 50ms bound before giving up
/// ```
/// -- proving the sabotaged `E_BUSY` is the OLD immediate kind, not the
/// new kind that only arrives after a real bounded wait; a hypothetical
/// "wait forever instead of bounded" regression would fail the adjacent
/// UPPER-bound assertion instead (this test would then observe `Err(12)`
/// correctly, but only after the full `HOLD_MS_LONG`, 900 ms, well past
/// `POLL_BOUND + SCHEDULING_SLACK`, 300 ms) -- between the two bounds,
/// this test's elapsed-time window is what actually pins "bounded", not
/// merely "eventually `E_BUSY`". Reverted, green again.
#[test]
fn release_on_a_busy_slot_that_never_clears_in_time_times_out_with_e_busy() {
    const HOLD_MS_LONG: u64 = 900; // well past POLL_BOUND + SCHEDULING_SLACK: never clears in time
    let engine = open_minimal_engine();
    let handle = registry::allocate(engine).expect("allocate must succeed on a fresh slot");

    let (worker, started) = hold_busy_for(handle, Duration::from_millis(HOLD_MS_LONG));
    wait_until_started(&started);
    assert!(
        !worker.is_finished(),
        "the worker must still be holding the slot BUSY when release is called"
    );

    // While the slot is deterministically BUSY (this file's whole harness
    // exists to make that true), probe `with_engine`'s own E_BUSY
    // rejection: API-REQ-27 lists E_BUSY among the handle-less failures
    // ("held thread-locally and drained with handle 0"), so the rejection
    // must park a real record in THIS thread's channel, naming the
    // operation in its message and App D's "api.dispatch" stage. Drained
    // immediately (take, not peek), so this probe leaves nothing pending
    // behind it.
    let probe = registry::with_engine(handle, "busy_record_probe", |_engine| BodyOutcome::Ok);
    assert_eq!(
        probe,
        Err(XnCode::Busy.as_i32()),
        "a second operation on a BUSY slot must be rejected with E_BUSY"
    );
    let busy_record = registry::take_pending_error()
        .expect("an E_BUSY rejection must park a record in the thread-local channel");
    assert!(
        busy_record.contains(&format!("\"code\":{}", XnCode::Busy.as_i32())),
        "the parked record must carry the E_BUSY catalog code: {busy_record}"
    );
    assert!(
        busy_record.contains(r#""stage":"api.dispatch""#),
        "the parked record must carry App D's dispatch-stage name: {busy_record}"
    );
    assert!(
        busy_record.contains("busy_record_probe"),
        "the parked record's message must name the rejected operation: {busy_record}"
    );
    assert_eq!(
        registry::take_pending_error(),
        None,
        "take_pending_error drains; the probe's record must not be re-reported"
    );

    let start = Instant::now();
    let result = registry::release(handle);
    let elapsed = start.elapsed();

    assert_eq!(
        result,
        Err(XnCode::Busy.as_i32()),
        "release must report E_BUSY once the poll bound is exceeded and the slot \
         still has not cleared (got {result:?} after {elapsed:?})"
    );
    assert!(
        elapsed <= POLL_BOUND + SCHEDULING_SLACK,
        "release must give up around the {POLL_BOUND:?} bound, not wait for the full \
         {HOLD_MS_LONG} ms body to finish; waited {elapsed:?}"
    );
    assert!(
        elapsed >= POLL_BOUND.saturating_sub(Duration::from_millis(10)),
        "release returned too fast ({elapsed:?}) to have genuinely waited out the \
         {POLL_BOUND:?} bound before giving up"
    );

    // Let the worker finish naturally and free its own slot, so this test
    // does not leak a permanently-BUSY slot (and a background thread) past
    // its own return -- the second, later close is what proves `release`'s
    // E_BUSY above really was "not yet", not "never".
    let body_result = worker.join().expect("worker thread must not panic");
    assert_eq!(
        body_result,
        Ok(()),
        "the synthetic busy body must report success"
    );
    assert_eq!(
        registry::release(handle),
        Ok(()),
        "once the slot is genuinely idle again, close must succeed"
    );
}
