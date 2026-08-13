//! App L C.3/C.6.8's `xn_cancel`, driven through the real `extern "C"`
//! symbol on a real `.pptx` fixture.
//!
//! **What these tests can and cannot observe, stated plainly up front.**
//! `xn_cancel` bumps a real per-handle epoch (`xenon_core::cancel::
//! CancelHandle`, the exact one `Engine::cancel_handle()` would hand out
//! for the same slot -- see `xenon_ffi::abi`'s own module doc comment for
//! the wiring). `Engine::render_png`/`Engine::model_view`/
//! `Engine::slide_count` still run to completion uninterruptibly on this
//! call path, so the bump itself has no visible effect on a single
//! `xn_render_png`/`xn_model_view`/`xn_slide_count` call's result -- this
//! file's own tests below (all of which drive those three symbols, never
//! `xn_verify`/`xn_serialize`) are written against exactly that gap. As of
//! a later run, `Engine::verify` and `Engine::serialize` DO poll a token
//! snapshotted from this same handle (see `xenon_core::cancel`'s own
//! module doc comment) and so CAN observe a cancel through
//! `xn_verify`/`xn_serialize`; that real-interruption behavior is covered
//! separately, in `tests/cancel_verify_serialize.rs`, not in this file.
//! What IS observable through the C ABI alone via the three symbols this
//! file exercises, and what the tests below pin, is `xn_cancel`'s own
//! return-code contract (App L C.6.8: "valid in every state except
//! CLOSED") and the one behavioral property that is genuinely testable
//! without a poll point on THIS file's own call paths: unlike every OTHER
//! handle-taking symbol in this crate, `xn_cancel` does not take the
//! `IDLE`-to-`BUSY` transition, so it must never block behind, or be
//! rejected by, a slot that is genuinely busy with another operation.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use xenon_ffi::abi::{xn_cancel, xn_close, xn_model_view, xn_open, xn_render_png, XnBlob, XnBuf};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::registry::XnHandle;

const XN_OK: i32 = 0;
const XN_E_INVALID_HANDLE: i32 = 14;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn open_fixture(file: &str) -> XnHandle {
    let bytes = fs::read(corpus_path(file)).expect("read fixture");
    let name = b"document";
    let blob = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
    assert_eq!(rc, XN_OK, "xn_open must succeed on {file}");
    handle
}

fn poisoned_out_buf() -> XnBuf {
    XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    }
}

/// `xn_cancel`'s own boundary/return-code contract, App L C.6.8 verbatim:
/// "increments the slot epoch; valid in every state except CLOSED
/// (`E_INVALID_HANDLE`); returns `XN_OK` even when idle (no-op by
/// construction)". Three states: a live, idle handle (`XN_OK`, and still
/// `XN_OK` on a second call -- idle cancellation is a no-op, not an
/// error); an invented handle that never named a real slot
/// (`E_INVALID_HANDLE`, never dereferenced); and a handle that WAS live
/// but has since been closed -- App L C.6.8's `CLOSED` state -- also
/// `E_INVALID_HANDLE`, via the exact same generation check every other
/// symbol in this crate uses.
///
/// **Proven load-bearing by sabotage-then-revert** (changing
/// `registry::cancel`'s `let slot = resolve(handle)?;` to unconditionally
/// use slot 0 instead of propagating `resolve`'s error): this test then
/// fails for real on its SECOND assertion, `xn_cancel(invented)` no longer
/// reports `E_INVALID_HANDLE` -- the observed failure is `assertion
/// `left == right` failed` / `left: 0` / `right: 14`, i.e. the invented
/// handle silently succeeds instead of being rejected. Reverted; green
/// again.
#[test]
fn xn_cancel_reports_xn_ok_for_a_live_handle_and_invalid_handle_for_invented_or_closed_ones() {
    let live = open_fixture("three-slides.pptx");
    assert_eq!(
        xn_cancel(live),
        XN_OK,
        "cancelling a live, idle handle must be XN_OK (App L C.6.8: no-op by construction)"
    );
    // Idempotent: a second cancel with nothing running in between is still fine.
    assert_eq!(xn_cancel(live), XN_OK);

    let invented = 0xFFFF_FFFF_0000_0001_u64;
    assert_eq!(
        xn_cancel(invented),
        XN_E_INVALID_HANDLE,
        "an invented handle must never be dereferenced, only compared"
    );

    assert_eq!(xn_close(live), XN_OK);
    assert_eq!(
        xn_cancel(live),
        XN_E_INVALID_HANDLE,
        "a closed handle is App L C.6.8's CLOSED state -- E_INVALID_HANDLE, \
         never a silent no-op"
    );
}

/// A handle that has been cancelled (possibly more than once) must keep
/// working normally for every OTHER symbol afterward: `xn_cancel` bumps an
/// epoch nothing on this call path polls yet (see this file's own module
/// doc comment), so it must never itself invalidate the handle, corrupt
/// the engine, or make a later call fail.
///
/// **Proven load-bearing by sabotage-then-revert** (changing
/// `registry::allocate` to store a BRAND NEW `CancelHandle::new()` in
/// `Slot::cancel` instead of cloning it from `engine.cancel_handle()`,
/// i.e. breaking the "same epoch as the real engine" wiring while leaving
/// every return code unchanged): this specific test still passes (it does
/// not probe which epoch is bumped), which is the honest limit stated in
/// this file's own module doc comment -- no test in this file can catch
/// that particular regression, because nothing on the C ABI polls the
/// epoch. What DOES catch a real regression here is covered by the
/// contract test above (return codes) and the busy-slot test below
/// (blocking behavior); this test's own sabotage target is instead
/// `registry::cancel` returning `Err(XnCode::Internal.as_i32())`
/// unconditionally after a successful bump, which fails this test's
/// `assert_eq!(xn_cancel(h), XN_OK)` for real (observed: `left: 99`,
/// `right: 0`). Reverted; green again.
#[test]
fn xn_cancel_does_not_disturb_the_handles_later_normal_use() {
    let h = open_fixture("three-slides.pptx");
    for _ in 0..5 {
        assert_eq!(xn_cancel(h), XN_OK);
    }

    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_model_view(h, query.as_ptr(), &mut out) }, XN_OK);
    let bytes = unsafe { core::slice::from_raw_parts(out.ptr, out.len) };
    let json = core::str::from_utf8(bytes)
        .expect("meta response is UTF-8 JSON")
        .to_string();
    unsafe { xn_free_buf(out) };
    assert!(
        json.contains(r#""slide_count":3"#),
        "the engine must still answer correctly after being cancelled: {json}"
    );

    assert_eq!(xn_close(h), XN_OK);
}

/// App L C.3's own reason `xn_cancel` is exempt from the `IDLE`-to-`BUSY`
/// transition every other handle-taking symbol enforces ("Every call
/// other than `xn_cancel`, `xn_take_last_error`, and `xn_close` makes the
/// `IDLE` to `BUSY` transition or returns `E_BUSY`"): cancelling a slot
/// that is genuinely `BUSY` with another operation is the entire point of
/// the symbol, so it must never itself return `E_BUSY`. This drives a
/// real overlap rather than asserting the property in the abstract: one
/// thread renders the SAME handle in a tight loop while the main thread
/// hammers `xn_cancel` against that same handle concurrently for as long
/// as the renders keep running. Two things are checked: not one of the
/// (typically several thousand) concurrent `xn_cancel` calls may return
/// anything but `XN_OK`, and every render must still succeed too (a
/// render cannot observe `E_CANCELLED` today -- see this file's own
/// module doc comment -- so a cancel mid-render must not make it fail
/// either).
///
/// **Proven load-bearing by sabotage-then-revert** (temporarily routing
/// `registry::cancel` through the SAME `IDLE`-to-`BUSY` compare-exchange
/// `with_engine` uses, i.e. requiring the slot be `IDLE` before bumping
/// the epoch and mapping a failed CAS to `E_BUSY`, exactly the shape
/// `xn_cancel`'s own doc comment says this crate must avoid): this test
/// then fails for real -- the observed failure is `assertion failed:
/// cancel_codes.iter().all(|&c| c == XN_OK)` with the printed
/// `cancel_codes` vector containing `12` (`E_BUSY`) alongside the `0`s,
/// i.e. `xn_cancel` genuinely got rejected while the render thread held
/// the slot `BUSY`. Reverted; green again.
#[test]
fn xn_cancel_never_blocks_on_or_is_rejected_by_a_busy_slot() {
    // The smallest real fixture (one slide, empty `p:spTree`) and a modest
    // iteration count deliberately: this test's job is to prove the
    // *shape* of the interaction (cancel never sees E_BUSY while a render
    // holds the slot), not to soak the slot for a long time, and an
    // uncontended tight spin loop on the main thread competing with the
    // render thread for CPU must not make routine `cargo test` runs slow.
    let h = open_fixture("minimal.pptx");
    let opts = CString::new("{}").unwrap();

    let renderer_done = Arc::new(AtomicBool::new(false));
    let render_ok_count = Arc::new(AtomicUsize::new(0));
    let render_failures: Arc<Mutex<Vec<i32>>> = Arc::new(Mutex::new(Vec::new()));

    let done_clone = Arc::clone(&renderer_done);
    let ok_clone = Arc::clone(&render_ok_count);
    let fail_clone = Arc::clone(&render_failures);
    let render_opts = opts;
    const RENDER_ITERATIONS: usize = 8;
    let renderer = std::thread::spawn(move || {
        for _ in 0..RENDER_ITERATIONS {
            let mut out = poisoned_out_buf();
            let rc = unsafe { xn_render_png(h, 0, render_opts.as_ptr(), &mut out) };
            if rc == XN_OK {
                ok_clone.fetch_add(1, Ordering::SeqCst);
                unsafe { xn_free_buf(out) };
            } else {
                fail_clone
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(rc);
            }
        }
        done_clone.store(true, Ordering::SeqCst);
    });

    // A short sleep between polls, not a bare spin: this loop's job is to
    // overlap the render loop often enough to prove the property, not to
    // win a CPU race against it -- an unyielding (or barely-yielding) spin
    // here contends `Slot::cancel`'s mutex hard enough to starve the
    // renderer thread of real progress on a low-core-count machine, which
    // is what turned an early version of this test's runtime from
    // milliseconds into minutes.
    let mut cancel_codes = Vec::new();
    while !renderer_done.load(Ordering::SeqCst) {
        cancel_codes.push(xn_cancel(h));
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    // A handful more once the renderer has reported done, so the trailing
    // idle tail is covered too (App L C.6.8's "even when idle" clause).
    for _ in 0..20 {
        cancel_codes.push(xn_cancel(h));
    }

    renderer.join().expect("render thread must not panic");

    assert!(
        cancel_codes.len() > RENDER_ITERATIONS,
        "the polling loop must have overlapped the render loop enough to \
         issue more xn_cancel calls than there were renders, got only {}",
        cancel_codes.len()
    );
    assert!(
        cancel_codes.iter().all(|&c| c == XN_OK),
        "xn_cancel must NEVER return anything but XN_OK against a live \
         handle, even while a render is genuinely in flight on it -- \
         E_BUSY (12) anywhere in this vector means xn_cancel took the \
         IDLE-to-BUSY transition it must not take: {cancel_codes:?}"
    );
    let failures = render_failures.lock().unwrap_or_else(|p| p.into_inner());
    assert!(
        failures.is_empty(),
        "every render must still succeed -- xn_render_png cannot observe \
         E_CANCELLED yet, so a concurrent cancel must not make it fail: {failures:?}"
    );
    assert_eq!(render_ok_count.load(Ordering::SeqCst), RENDER_ITERATIONS);

    assert_eq!(xn_close(h), XN_OK);
}
