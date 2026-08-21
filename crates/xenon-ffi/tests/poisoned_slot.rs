//! App L C.3's `POISONED` slot state: "After `E_INTERNAL` the handle is
//! poisoned: every subsequent call returns `E_INTERNAL` until close. All
//! other errors leave the handle valid" (`appendix/appL-body.tex` line 54),
//! against the normative five-state sketch's `POISONED` (line 174) and its
//! own "panic mid-output" tested scenario (line 191).
//!
//! **Why an integration test and not `#[cfg(test)] mod tests`.** Same
//! rationale `tests/c_abi.rs`'s own module doc comment gives: this file
//! links `xenon-ffi` the way any other in-workspace consumer does and can
//! only reach `pub` items (`xenon_ffi::registry::{allocate, with_engine,
//! release, BodyOutcome}`, `xenon_ffi::guard::{call_guarded_tagged,
//! Guarded}`), so a passing test here proves the EXPORTED contract, not a
//! Rust-shaped shadow of it reachable only from inside the crate.
//!
//! **Why `registry::with_engine` directly and not the `xn_*` C ABI.** The
//! gap this test proves closed is specifically the seam between
//! `guard::call_guarded_tagged`'s `Guarded::Panicked` tag and
//! `registry::with_engine`'s `IDLE`-vs-`POISONED` decision on exit — an
//! internal wiring question `abi.rs`'s `extern "C"` symbols only exercise
//! indirectly (none of them has a way to force one of `Engine`'s own
//! methods to panic on demand). Driving `with_engine` directly with a
//! deliberately panicking closure is the direct test of that wiring;
//! `handle_lifecycle.rs` and `c_abi.rs` already cover the `xn_open`/
//! `xn_close` ABI surface itself.
//!
//! **Why one `#[test]` function.** Same reason `handle_lifecycle.rs` gives
//! for its own single test: the registry is one process-global table
//! (SPEC-02's "single sanctioned exception to ARCH-REQ-3"), and `cargo
//! test` runs a binary's `#[test]`s as concurrent threads of the same
//! process. A second test in this file would race this one for slots.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::error::{XnCode, XnError};
use xenon_ffi::guard::{call_guarded_tagged, Guarded};
use xenon_ffi::registry::{self, BodyOutcome};

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

/// Silence the global panic hook for the duration of `body` (a deliberate
/// test panic is noisy on stderr otherwise) and always restore the
/// previous hook afterward, even if `body` itself panics past
/// `call_guarded_tagged` -- the exact "sabotage removed containment"
/// failure mode this test's own sabotage check exercises. Same pattern
/// `guard.rs`'s own test module uses, duplicated here rather than shared
/// because it is not `pub` from that crate-internal `#[cfg(test)]` module.
fn with_silenced_panic_hook<R>(body: impl FnOnce() -> R + std::panic::UnwindSafe) -> R {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(body);
    std::panic::set_hook(prev);
    match result {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e),
    }
}

/// Wrap a `Guarded<()>` (what `call_guarded_tagged` returns) into the
/// `BodyOutcome` `with_engine`'s `body` closure must report -- the exact
/// three-armed match `abi.rs`'s `engine_bytes`/`xn_slide_count` use for
/// real symbols, reproduced here so this test drives the identical wiring.
fn outcome_of(guarded: Guarded<()>) -> BodyOutcome {
    match guarded {
        Guarded::Ran(Ok(())) => BodyOutcome::Ok,
        Guarded::Ran(Err(err)) => BodyOutcome::Err(err),
        Guarded::Panicked(err) => BodyOutcome::Panicked(err),
    }
}

#[test]
fn with_engine_poisons_the_slot_on_a_caught_panic_and_short_circuits_until_close() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let blob = Blob {
        name: "document",
        bytes: &bytes,
    };
    let engine = Engine::open(&[blob], "{}").expect("Engine::open must succeed on a real fixture");
    let handle = registry::allocate(engine).expect("allocate must succeed on a fresh slot");

    // ---- 1. Force a real panic through call_guarded_tagged, inside the
    // body with_engine runs -- App L C.3's "panic mid-output" scenario. ----
    let first = with_silenced_panic_hook(|| {
        registry::with_engine(handle, "poison_test", |_engine| {
            outcome_of(call_guarded_tagged(
                "poison_test",
                || -> Result<(), XnError> {
                    panic!("deliberate panic for the POISONED slot state test");
                },
            ))
        })
    });
    assert_eq!(
        first,
        Err(XnCode::Internal.as_i32()),
        "a caught panic must surface as E_INTERNAL on the call that caused it"
    );

    // ---- 2. A second, ordinary call on the SAME handle must be rejected
    // BEFORE body runs -- proving the short-circuit at with_engine's entry,
    // not just an incidental second failure. A body that could still run
    // and set `body_ran` would mean the slot fell into the generic E_BUSY
    // arm (or worse, IDLE) instead of being recognized as POISONED. ----
    let body_ran = Cell::new(false);
    let second = registry::with_engine(handle, "second_call", |_engine| {
        body_ran.set(true);
        BodyOutcome::Ok
    });
    assert_eq!(
        second,
        Err(XnCode::Internal.as_i32()),
        "App L C.3: every subsequent call on a poisoned handle returns E_INTERNAL until close"
    );
    assert!(
        !body_ran.get(),
        "a POISONED slot must reject the call before body is ever invoked, not merely fail it"
    );

    // ---- 2b. The API-REQ-27 record routing around POISONED, both halves
    // of `with_engine`'s documented judgment call ("only if that cell is
    // empty"). First half: the rejection in step 2 must NOT have clobbered
    // the root-cause record — the slot's cell still holds the contained
    // panic's own record (real stage, real panic message), not a generic
    // rejection one. ----
    let root_cause = registry::take_last_error(handle)
        .expect("a poisoned handle must still resolve for take_last_error")
        .expect("the contained panic must have left a record in the slot's cell");
    assert!(
        root_cause.contains("deliberate panic for the POISONED slot state test"),
        "the record drained after a poisoned-slot rejection must still be the \
         ORIGINAL panic's (root cause preserved, not clobbered by the rejection): {root_cause}"
    );
    assert!(
        root_cause.contains("\"code\":99"),
        "the panic record must carry E_INTERNAL's catalog code: {root_cause}"
    );

    // Second half: with the cell now drained, a FURTHER call on the still-
    // poisoned handle must plant a fresh record (naming the poisoned
    // state), so a caller that already retrieved the root cause never gets
    // an empty buffer for a call that genuinely failed. ----
    let third = registry::with_engine(handle, "third_call", |_engine| BodyOutcome::Ok);
    assert_eq!(
        third,
        Err(XnCode::Internal.as_i32()),
        "the slot must still be POISONED after its record was drained"
    );
    let rejection_record = registry::take_last_error(handle)
        .expect("a poisoned handle must still resolve for take_last_error")
        .expect("a poisoned-slot rejection against an EMPTY cell must plant a fresh record");
    assert!(
        rejection_record.contains("poisoned") && rejection_record.contains("third_call"),
        "the fresh record must name the poisoned state and the rejected operation: \
         {rejection_record}"
    );
    assert!(
        rejection_record.contains("\"code\":99"),
        "the rejection record must carry E_INTERNAL's catalog code: {rejection_record}"
    );

    // ---- 3. close still succeeds from POISONED -- C.3's "until close". ----
    assert_eq!(
        registry::release(handle),
        Ok(()),
        "a poisoned handle must still be closeable, not stuck"
    );

    // The slot is freed: the same handle value is retired (generation
    // bumped), so a further call against it is a plain E_INVALID_HANDLE,
    // not another E_INTERNAL -- proving close actually cleared POISONED
    // rather than merely tolerating it. Since this run, that rejection
    // also parks an API-REQ-27 record in the thread-local channel (the
    // spec's own handle-less list names E_INVALID_HANDLE); drained here
    // so this test leaves nothing pending behind it.
    let after_close = registry::with_engine(handle, "after_close", |_engine| BodyOutcome::Ok);
    assert_eq!(
        after_close,
        Err(XnCode::InvalidHandle.as_i32()),
        "the closed slot's handle must be retired, proving release() actually freed it"
    );
    let stale_record = registry::take_pending_error()
        .expect("an E_INVALID_HANDLE rejection must park a thread-local record");
    assert!(
        stale_record.contains("\"code\":14") && stale_record.contains("after_close"),
        "the parked record must carry E_INVALID_HANDLE's code and name the \
         rejected operation: {stale_record}"
    );
}
