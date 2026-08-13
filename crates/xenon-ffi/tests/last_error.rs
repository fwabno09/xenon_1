//! App L C.1/C.6.8's `xn_take_last_error` surface, driven through the real
//! `extern "C"` symbol on real `.pptx` fixtures: the API-REQ-27 record
//! every other symbol already builds and, until this run, nothing ever
//! read back.
//!
//! **Why these tests may safely share one process with default parallel
//! test execution** (unlike `tests/handle_lifecycle.rs`, which is
//! deliberately ONE `#[test]` per file because its assertions depend on
//! *which* slot a handle names). None of the assertions below depend on
//! slot identity, generation values, or table occupancy — only on "handle
//! A's own record is not handle B's record", which holds under any
//! interleaving because [`xenon_ffi::registry::Slot::last_error`] is a
//! per-slot cell, not a shared one. The one test that touches the
//! handle-less, thread-local half of the channel
//! (`xn_take_last_error_drains_the_thread_local_channel_for_handle_less_failures`)
//! always fully drains what it sets before returning, so it leaves nothing
//! behind for a later test that happens to reuse the same OS thread from
//! `cargo test`'s thread pool to observe.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{
    xn_close, xn_model_view, xn_open, xn_render_png, xn_take_last_error, XnBlob, XnBuf,
};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::registry::XnHandle;

const XN_OK: i32 = 0;
const XN_E_INVALID_ARG: i32 = 1;
const XN_E_RANGE: i32 = 6;
const XN_E_QUERY: i32 = 11;
const XN_E_INVALID_HANDLE: i32 = 14;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn poisoned_out_buf() -> XnBuf {
    XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    }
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

/// Read an engine-owned buffer back the way a C caller does, exactly the
/// helper `tests/c_abi.rs` already uses.
fn read_buf(buf: &XnBuf) -> String {
    assert!(!buf.ptr.is_null(), "a successful call must fill ptr");
    assert_eq!(buf.cap, buf.len, "exactly-sized buffers (crate::buf)");
    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    core::str::from_utf8(bytes)
        .expect("records are UTF-8 JSON")
        .to_string()
}

/// The handle-less half of the channel (App L C.1: "for failures where no
/// usable handle exists (`xn_open`, `E_INVALID_HANDLE`, `E_BUSY`), the
/// record is held in thread-local storage and drained by the same call
/// with handle 0"), and the "take" (drain, not peek) semantics C.6.8 names
/// explicitly ("drains; empty record (len 0) if none").
///
/// Three properties, in order: (1) nothing pending before any failure —
/// `XN_OK` with an empty buffer, not an error; (2) a real `xn_open`
/// failure populates the channel with a real API-REQ-27 record naming the
/// right catalog code and stage; (3) a SECOND `xn_take_last_error(0, ...)`
/// call with no intervening failure reports nothing — the exact "take
/// drains" property this project's own task brief calls out as the one to
/// test specifically.
///
/// **Proven load-bearing by sabotage-then-revert**: changing
/// `registry::take_pending_error`'s `cell.borrow_mut().take()` to
/// `cell.borrow().clone()` (peek instead of drain) makes property (3) fail
/// for real — the observed panic is `thread '...' panicked at
/// crates\xenon-ffi\tests\last_error.rs:150:5: a second xn_take_last_error
/// with no intervening failure must report NOTHING, not the previous
/// call's already-retrieved record` — the second call re-reports the first
/// call's already-retrieved record instead of reporting nothing. Reverted;
/// green again (all three tests in this file pass).
#[test]
fn xn_take_last_error_drains_the_thread_local_channel_for_handle_less_failures() {
    // ---- 1. Nothing has failed yet on this thread -------------------------
    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(0, &mut out) }, XN_OK);
    assert!(
        out.ptr.is_null(),
        "no prior failure on this thread must mean an empty (zeroed) record"
    );
    assert_eq!(out.len, 0);
    unsafe { xn_free_buf(out) }; // the header's unconditional-cleanup idiom

    // ---- 2. A real, handle-less xn_open failure populates the channel ----
    let garbage = b"this is not a zip file at all, just text";
    let name = b"document";
    let blob = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: garbage.as_ptr(),
        len: garbage.len(),
    };
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
    assert_ne!(rc, XN_OK, "garbage bytes must fail xn_open");
    assert_eq!(handle, 0);

    let mut out2 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(0, &mut out2) }, XN_OK);
    let record = read_buf(&out2);
    unsafe { xn_free_buf(out2) };
    assert!(
        record.contains(&format!("\"code\":{rc}")),
        "the record's own code field must agree with xn_open's return code: {record}"
    );
    assert!(
        record.contains(r#""stage":"open""#),
        "the record must name the stage it failed in: {record}"
    );
    assert!(
        record.contains(r#""error_version":"0.1""#),
        "the record must be a real API-REQ-27 record, not a placeholder: {record}"
    );

    // ---- 3. "take" drains: a second call with no new failure is empty ----
    let mut out3 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(0, &mut out3) }, XN_OK);
    assert!(
        out3.ptr.is_null(),
        "a second xn_take_last_error with no intervening failure must \
         report NOTHING, not the previous call's already-retrieved record"
    );
    assert_eq!(out3.len, 0);
    unsafe { xn_free_buf(out3) };
}

/// App L C.1's per-handle half of the channel, and the property this
/// project's own task brief singles out: two live handles that each fail
/// differently must not clobber each other's record. `h1` fails with
/// `E_QUERY` (an unknown `model_view` query kind); `h2` fails with
/// `E_RANGE` (an out-of-range slide index) — two different catalog codes
/// on two different handles, drained in the SAME order they failed, each
/// reporting only its own.
///
/// **Proven load-bearing by sabotage-then-revert**: changing
/// `registry::with_engine`'s per-slot store (`*lock_last_error(slot) =
/// Some(...)`) and `registry::take_last_error`'s per-slot read to both go
/// through a single shared `static Mutex<Option<String>>` instead (the
/// exact "shared global two handles could interleave on" hazard this
/// design avoids) makes this test fail for real: the panic reads `h1's
/// record must carry ITS OWN E_QUERY code, not h2's:
/// {"error_version":"0.1","code":6,"name":"E_RANGE","stage":"render_png",
/// "message":"slide index 3 out of range ...` — draining `h1` returns
/// `h2`'s `E_RANGE` record instead of `h1`'s own `E_QUERY` one. Reverted;
/// green again (all three tests in this file pass).
#[test]
fn xn_take_last_error_two_handles_do_not_clobber_each_others_last_error() {
    let h1 = open_fixture("three-slides.pptx");
    let h2 = open_fixture("three-slides.pptx");
    assert_ne!(h1, h2, "two opens must not share a handle");

    // Fail h1: an unknown model_view query kind is E_QUERY.
    let bad_query = CString::new(r#"{"kind":"bogus"}"#).unwrap();
    let mut mv_out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(h1, bad_query.as_ptr(), &mut mv_out) },
        XN_E_QUERY
    );

    // Fail h2: slide index 3 is one past the end of a three-slide deck.
    let opts = CString::new("{}").unwrap();
    let mut render_out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(h2, 3, opts.as_ptr(), &mut render_out) },
        XN_E_RANGE
    );

    // Drain h1 first: must be the E_QUERY record, never h2's E_RANGE one.
    let mut out1 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h1, &mut out1) }, XN_OK);
    let record1 = read_buf(&out1);
    unsafe { xn_free_buf(out1) };
    assert!(
        record1.contains(&format!("\"code\":{XN_E_QUERY}")),
        "h1's record must carry ITS OWN E_QUERY code, not h2's: {record1}"
    );
    assert!(
        !record1.contains(&format!("\"code\":{XN_E_RANGE}")),
        "h1's record must not have been clobbered by h2's failure: {record1}"
    );

    // Drain h2 second: must be the E_RANGE record, never h1's E_QUERY one.
    let mut out2 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h2, &mut out2) }, XN_OK);
    let record2 = read_buf(&out2);
    unsafe { xn_free_buf(out2) };
    assert!(
        record2.contains(&format!("\"code\":{XN_E_RANGE}")),
        "h2's record must carry ITS OWN E_RANGE code, not h1's: {record2}"
    );
    assert!(
        !record2.contains(&format!("\"code\":{XN_E_QUERY}")),
        "h2's record must not have been clobbered by h1's failure: {record2}"
    );

    // Each handle's channel is independently drained now.
    let mut after1 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h1, &mut after1) }, XN_OK);
    assert!(after1.ptr.is_null(), "h1's record must now be drained");
    unsafe { xn_free_buf(after1) };
    let mut after2 = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h2, &mut after2) }, XN_OK);
    assert!(after2.ptr.is_null(), "h2's record must now be drained");
    unsafe { xn_free_buf(after2) };

    assert_eq!(xn_close(h1), XN_OK);
    assert_eq!(xn_close(h2), XN_OK);
}

/// `xn_take_last_error`'s own boundary checks: the null-out-parameter
/// guard (checked first, same precondition order every other symbol in
/// this module follows), and an invented/stale handle reported as
/// `E_INVALID_HANDLE` rather than dereferenced.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_take_last_error`'s `if out_json.is_null() { return E_INVALID_ARG; }`
/// guard): `cargo test -p xenon-ffi --test last_error
/// xn_take_last_error_rejects_null_out_and_reports_invalid_handle_for_an_invented_one`
/// then aborts the whole test process instead of failing an assertion —
/// the real observed output is `process didn't exit successfully:
/// ...last_error-*.exe ... (exit code: 0xc0000005, STATUS_ACCESS_VIOLATION)`,
/// i.e. the null `out_json.write(buf::empty())` genuinely segfaults rather
/// than being caught by any assertion. Reverted; green again (all three
/// tests in this file pass).
#[test]
fn xn_take_last_error_rejects_null_out_and_reports_invalid_handle_for_an_invented_one() {
    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_take_last_error(0, core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // A live handle, so the invented one below is a genuine forgery, not
    // an accident of an empty table.
    let live = open_fixture("three-slides.pptx");

    // An invented handle with a slot index far past the table: reported,
    // never dereferenced, and the out-buffer is still zeroed.
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_take_last_error(0xFFFF_FFFF_0000_0001, &mut out) },
        XN_E_INVALID_HANDLE
    );
    assert!(out.ptr.is_null());
    assert_eq!(out.len, 0);
    unsafe { xn_free_buf(out) };

    assert_eq!(xn_close(live), XN_OK);
}
