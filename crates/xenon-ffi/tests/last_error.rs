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
//! handle-less, thread-local half of the channel — and since the run that
//! populated API-REQ-27 records at the raw precondition-rejection sites,
//! that is most of them — always fully drains what it sets before
//! returning, so each leaves nothing behind for a later test that happens
//! to reuse the same OS thread from `cargo test`'s thread pool to observe.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{
    xn_cancel, xn_close, xn_model_view, xn_open, xn_render_png, xn_take_last_error, XnBlob, XnBuf,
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
/// `E_INVALID_HANDLE` rather than dereferenced — plus, since the run that
/// populated records at the raw rejection sites, the fact that BOTH of
/// those failures record against the thread channel and the latest one
/// wins (App L C.1's own overwrite rule), observed via a real drain at the
/// end.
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

    // Both failures above are themselves recorded (API-REQ-27 has no
    // exemption for the retrieval symbol), and both are handle-less, so
    // they share the thread channel — which makes this the natural place
    // to observe App L C.1's "latest failure wins if two occur before
    // retrieval": the null-out E_INVALID_ARG record from the top of this
    // test was overwritten by the invented-handle E_INVALID_HANDLE one,
    // and ONE drain returns the latter alone.
    let mut recorded = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(0, &mut recorded) }, XN_OK);
    let record = read_buf(&recorded);
    unsafe { xn_free_buf(recorded) };
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_HANDLE}"))
            && record.contains("xn_take_last_error"),
        "the drained record must be the invented-handle failure's own: {record}"
    );
    assert!(
        // A trailing comma, not a bare substring check: "code":14 (the
        // record actually present) contains "code":1 as a plain prefix, so
        // an undelimited check here would pass even if latest-failure-wins
        // were broken and the ARG record were still present. The JSON
        // record's own field order (`XnError::with_details`'s literal
        // format string) always follows `code` with a comma before `name`.
        !record.contains(&format!("\"code\":{XN_E_INVALID_ARG},")),
        "latest failure wins: the earlier null-out record must have been \
         overwritten, not queued: {record}"
    );

    // Fully drained: nothing left for a later test on this thread.
    let mut empty = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(0, &mut empty) }, XN_OK);
    assert!(empty.ptr.is_null(), "the channel must be drained");
    unsafe { xn_free_buf(empty) };

    assert_eq!(xn_close(live), XN_OK);
}

/// Drain one channel through the real C symbol and hand back the record,
/// asserting there was one. The tests below call this after every raw
/// precondition failure they provoke — both to make the assertion and to
/// honor this file's drain-before-returning discipline (module doc
/// comment).
fn drain_record(h_or_0: XnHandle) -> String {
    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h_or_0, &mut out) }, XN_OK);
    let record = read_buf(&out);
    unsafe { xn_free_buf(out) };
    record
}

/// Assert the channel `h_or_0` names is empty (a fresh `xn_take_last_error`
/// reports the documented "nothing pending" empty buffer).
fn assert_drained(h_or_0: XnHandle) {
    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(h_or_0, &mut out) }, XN_OK);
    assert!(
        out.ptr.is_null(),
        "channel {h_or_0:#x} must have been fully drained"
    );
    assert_eq!(out.len, 0);
    unsafe { xn_free_buf(out) };
}

/// API-REQ-27 records at raw NULL-pointer rejection sites, one failure per
/// channel half: `xn_open`'s null out-parameter is a handle-less failure
/// (no handle exists during open — drains with 0), while a null
/// out-parameter on a symbol called WITH a live handle is that handle's
/// own failure (API-REQ-27's handle-less list is only open/
/// `E_INVALID_HANDLE`/`E_BUSY`, so `E_INVALID_ARG` on a live handle drains
/// per-handle).
#[test]
fn null_pointer_rejections_record_on_the_channel_their_handle_selects() {
    // Handle-less half: xn_open with a null `out`.
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let name = b"document";
    let blob = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    let opts = CString::new("{}").unwrap();
    assert_eq!(
        unsafe { xn_open(&blob, 1, opts.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_ARG}"))
            && record.contains(r#""stage":"api.validate""#)
            && record.contains("xn_open: out is NULL"),
        "xn_open's null-out rejection must park a real record on the \
         thread channel naming the symbol and argument: {record}"
    );
    assert!(
        record.contains(r#""error_version":"0.1""#),
        "the record must be a real API-REQ-27 record: {record}"
    );
    assert_drained(0);

    // Per-handle half: a live handle, a null out-parameter.
    let live = open_fixture("minimal.pptx");
    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    assert_eq!(
        unsafe { xn_model_view(live, query.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );
    let record = drain_record(live);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_ARG}"))
            && record.contains(r#""stage":"api.validate""#)
            && record.contains("xn_model_view: out_json is NULL"),
        "a null out-parameter on a LIVE handle must record against that \
         handle's own cell, not the thread channel: {record}"
    );
    assert_drained(live);
    // ... and nothing leaked onto the thread channel for it.
    assert_drained(0);
    assert_eq!(xn_close(live), XN_OK);
}

/// API-REQ-27 records at the non-UTF-8 `const char*` rejection sites (App
/// L C.3's "UTF-8 validation of `const char*` arguments"), again one
/// failure per channel half: `xn_open`'s `opts_json` (handle-less) and
/// `xn_model_view`'s `query_json` on a live handle (per-handle).
#[test]
fn invalid_utf8_rejections_record_invalid_arg_with_the_validate_stage() {
    // 0xFF can begin no UTF-8 sequence; NUL-terminated so CStr stops there.
    let bad_utf8: [u8; 3] = [0xFF, 0xFE, 0x00];
    let bad_ptr = bad_utf8.as_ptr().cast::<core::ffi::c_char>();

    // Per-handle half.
    let live = open_fixture("minimal.pptx");
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(live, bad_ptr, &mut out) },
        XN_E_INVALID_ARG
    );
    assert!(
        out.ptr.is_null(),
        "the failed call must zero its out-buffer"
    );
    unsafe { xn_free_buf(out) };
    let record = drain_record(live);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_ARG}"))
            && record.contains(r#""stage":"api.validate""#)
            && record.contains("xn_model_view: query_json is not valid UTF-8"),
        "a non-UTF-8 query on a live handle must record per-handle, naming \
         the symbol and argument: {record}"
    );
    assert_drained(live);
    assert_eq!(xn_close(live), XN_OK);

    // Handle-less half.
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let name = b"document";
    let blob = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    let mut handle: XnHandle = 0;
    assert_eq!(
        unsafe { xn_open(&blob, 1, bad_ptr, &mut handle) },
        XN_E_INVALID_ARG
    );
    assert_eq!(handle, 0);
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_ARG}"))
            && record.contains("xn_open: opts_json is not valid UTF-8"),
        "xn_open's non-UTF-8 opts rejection must park a thread-channel \
         record naming the argument: {record}"
    );
    assert_drained(0);
}

/// API-REQ-27 records at `xn_open`'s blob-grammar rejection sites — the
/// pre-dereference bounds this boundary checks before forming any slice
/// over caller memory. All handle-less by construction (no handle exists
/// during open); each record's message names the offending field, value,
/// and bound, which is exactly the "status code alone is not actionable"
/// gap API-REQ-27 exists to close.
#[test]
fn blob_grammar_rejections_record_the_offending_field_and_bound() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let name = b"document";
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;

    // name_len 0: non-null name pointer, zero length.
    let zero_name_len = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: 0,
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    assert_eq!(
        unsafe { xn_open(&zero_name_len, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_ARG}"))
            && record.contains("blobs[0].name_len 0")
            && record.contains("1..=256"),
        "the name_len rejection's record must name the field, the observed \
         value, and the API-REQ-28 bound: {record}"
    );
    assert_drained(0);

    // n_blobs past the API-REQ-28 attachment ceiling (64). Rejected before
    // any slice is formed over `blobs`, so passing a one-element array
    // with a wild count is safe BECAUSE this check exists.
    let one_good = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    assert_eq!(
        unsafe { xn_open(&one_good, 65, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    let record = drain_record(0);
    assert!(
        record.contains("n_blobs 65") && record.contains("1..=64"),
        "the n_blobs rejection's record must name the observed count and \
         the ceiling: {record}"
    );
    assert_drained(0);
}

/// API-REQ-27's own words for the stale/invented-handle class: "handle-less
/// failures (open, E_INVALID_HANDLE, E_BUSY) are held thread-locally and
/// drained with handle 0" — a stale handle cannot store a record against
/// the slot it no longer names, so EVERY symbol's E_INVALID_HANDLE
/// rejection must land on the thread channel, whichever layer rejected it
/// (`registry::with_engine` dispatch for `xn_render_png`, `xn_close`'s and
/// `xn_cancel`'s own resolve failures at the ABI layer).
#[test]
fn stale_handle_rejections_from_every_layer_drain_with_handle_zero() {
    let stale = open_fixture("minimal.pptx");
    assert_eq!(xn_close(stale), XN_OK, "first close retires the handle");

    // Through with_engine's dispatch (an operation symbol).
    let opts = CString::new("{}").unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(stale, 0, opts.as_ptr(), &mut out) },
        XN_E_INVALID_HANDLE
    );
    assert!(out.ptr.is_null());
    unsafe { xn_free_buf(out) };
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_HANDLE}"))
            && record.contains(r#""stage":"api.dispatch""#)
            && record.contains("render_png: stale or unknown handle"),
        "a stale handle on an operation symbol must park a thread-channel \
         record naming the operation: {record}"
    );
    assert_drained(0);

    // Through xn_close's own resolve failure (the double-close App L
    // C.6.8 explicitly blesses in teardown loops).
    assert_eq!(xn_close(stale), XN_E_INVALID_HANDLE);
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_HANDLE}"))
            && record.contains("xn_close: stale or unknown handle"),
        "a double-close must record its own E_INVALID_HANDLE: {record}"
    );
    assert_drained(0);

    // Through xn_cancel's resolve failure.
    assert_eq!(xn_cancel(stale), XN_E_INVALID_HANDLE);
    let record = drain_record(0);
    assert!(
        record.contains(&format!("\"code\":{XN_E_INVALID_HANDLE}"))
            && record.contains("xn_cancel: stale or unknown handle"),
        "xn_cancel on a stale handle must record too: {record}"
    );
    assert_drained(0);
}
