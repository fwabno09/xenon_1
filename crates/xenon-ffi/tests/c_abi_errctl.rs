//! App L C.6.8 / C.13 conformance for the three symbols that make the
//! boundary *diagnosable*: `xn_take_last_error`, `xn_get_library_info`,
//! and `xn_version` — driven the way a C caller drives them, on real
//! `.pptx` files from `corpus/00_smoke/`.
//!
//! **Why a second integration file rather than more of `c_abi.rs`.** Same
//! reason that one is outside the crate (see its header): a `tests/`
//! binary links `xenon-ffi` as any other consumer does and can only touch
//! `pub` items, so what is under test is the ABI rather than a Rust-shaped
//! shadow of it. Split from `c_abi.rs` because these tests share a
//! different set of fixtures and helpers (failure-producing inputs and
//! record parsing, rather than success-path buffer round-trips).
//!
//! **The one thing to know before reading the isolation tests.** Cargo
//! runs the `#[test]` functions of ONE test binary on several threads by
//! default, and the slot registry is process-wide within that binary. The
//! per-handle assertions below are therefore written to be independent of
//! what any concurrent test is doing: they never assert on a *slot index*,
//! never assert that the registry is empty, and compare `open_handles`
//! only as a delta they themselves caused. The handle-less
//! (`h_or_0 == 0`) channel needs no such care — it is thread-local, and a
//! test function owns its thread.
//!
//! **What these tests do NOT prove.** They run in-process, so they
//! exercise the symbols' bodies and the calling convention rustc
//! generates, not a real cross-language link against
//! `xenon_ffi.dll`/`libxenon_ffi.a`. And they say nothing about
//! `xn_cancel`, which does not exist — see `src/abi.rs`'s module doc for
//! why.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::{CStr, CString};
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{xn_close, xn_model_view, xn_open, XnBlob, XnBuf};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::info::xn_get_library_info;
use xenon_ffi::lasterr::{xn_take_last_error, xn_version};
use xenon_ffi::registry::XnHandle;

/// The frozen catalog values App L C.7's header `#define`s, restated here
/// as literals on purpose: a test that imported `XnCode` would still pass
/// if somebody renumbered the enum, and API-REQ-25 says the numbers
/// themselves are frozen.
const XN_OK: i32 = 0;
const XN_E_INVALID_ARG: i32 = 1;
const XN_E_NOT_OPC: i32 = 2;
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

fn document_blob(name: &[u8], bytes: &[u8]) -> XnBlob {
    XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    }
}

fn open_fixture(file: &str) -> (Vec<u8>, XnHandle) {
    let bytes = fs::read(corpus_path(file)).expect("read fixture");
    let name = b"document";
    let blob = document_blob(name, &bytes);
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
    assert_eq!(rc, XN_OK, "xn_open must succeed on {file}");
    assert_ne!(
        handle, 0,
        "a successful xn_open must not hand back handle 0"
    );
    (bytes, handle)
}

/// Bytes that are definitely not an OPC package, so `xn_open` fails with a
/// real engine error carrying a real API-REQ-27 record (as opposed to a
/// boundary precondition failure, which is a different code path).
const NOT_A_ZIP: &[u8] = b"this is not a zip file at all, just text";

/// Run a failing `xn_open` and return the code, leaving its record parked
/// in the calling thread's channel.
fn open_failure() -> i32 {
    let name = b"document";
    let blob = document_blob(name, NOT_A_ZIP);
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) }
}

/// A caller-side `XnBuf` variable pre-filled with a bogus pointer, so
/// "the callee zeroed my out-parameter" is distinguishable from "the
/// callee left my zeroes alone".
fn poisoned_out_buf() -> XnBuf {
    XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    }
}

/// Drain `handle`'s channel and return `(rc, Option<record>)`. `None` is
/// App L C.6.8's "empty record (len 0) if none", asserted here to be the
/// fully zeroed buffer rather than merely a zero length — a caller's
/// unconditional `xn_free_buf` depends on the whole struct being `{0}`.
fn take_error(handle: XnHandle) -> (i32, Option<String>) {
    let mut buf = poisoned_out_buf();
    let rc = unsafe { xn_take_last_error(handle, &mut buf) };
    if rc != XN_OK {
        return (rc, None);
    }
    if buf.ptr.is_null() {
        assert_eq!(buf.len, 0, "an empty record must have len 0");
        assert_eq!(buf.cap, 0, "an empty record must have cap 0");
        return (rc, None);
    }
    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    let text = core::str::from_utf8(bytes)
        .expect("an API-REQ-27 record is UTF-8 JSON")
        .to_string();
    unsafe { xn_free_buf(buf) };
    (rc, Some(text))
}

/// Ask `handle` a query that is guaranteed to fail with `E_QUERY`, with
/// `kind` echoed into the record's `message` so one handle's record is
/// distinguishable from another's.
fn failing_query(handle: XnHandle, kind: &str) -> i32 {
    let query = CString::new(format!("{{\"kind\":\"{kind}\"}}")).unwrap();
    let mut out = poisoned_out_buf();
    unsafe { xn_model_view(handle, query.as_ptr(), &mut out) }
}

// ---------------------------------------------------------------------
// xn_take_last_error: the record finally has a reader
// ---------------------------------------------------------------------

/// The headline: a failing `xn_open` no longer throws its API-REQ-27
/// record away. Before this run every symbol returned a bare `int32_t`
/// and `XnError::record()` had no consumer outside `xenon-core`'s own
/// tests; this asserts the whole six-field record crosses the C ABI.
///
/// The field ORDER is pinned, not just the field set: App D's per-code
/// worked examples fix it as `error_version, code, name, stage, message,
/// details`, and a binding that indexes the JSON textually (App F's
/// `ctypes` example reads the buffer as raw bytes) would be broken by a
/// reorder that a `contains`-only test would wave through.
#[test]
fn take_last_error_returns_the_full_api_req_27_record_for_a_failed_open() {
    assert_eq!(open_failure(), XN_E_NOT_OPC);

    let (rc, record) = take_error(0);
    assert_eq!(rc, XN_OK, "draining is not itself a failure");
    let record = record.expect("a failed xn_open must park a record in the thread channel");

    assert!(
        record.starts_with(r#"{"error_version":"0.1","code":2,"name":"E_NOT_OPC","stage":""#),
        "record must open with App D's exact field order, got: {record}"
    );
    assert!(
        record.contains(r#""message":""#),
        "record must carry a message field, got: {record}"
    );
    assert!(
        record.ends_with("}"),
        "record must be a closed JSON object, got: {record}"
    );
    assert!(
        record.contains(r#""details":"#),
        "record must carry a details field, got: {record}"
    );
}

/// "Take" is the load-bearing word in the symbol's name (App L C.6.8:
/// "drains"). A second call with no intervening failure must report the
/// empty record, not replay the first one.
///
/// This is the assertion that separates a real drain from a peek. A
/// caller that polls `xn_take_last_error` after every call — the obvious
/// C idiom — would otherwise attribute a stale failure to a call that
/// succeeded, which is a diagnostic that actively lies.
#[test]
fn take_last_error_moves_the_record_out_so_a_second_call_reports_nothing() {
    assert_eq!(open_failure(), XN_E_NOT_OPC);

    let (rc, first) = take_error(0);
    assert_eq!(rc, XN_OK);
    assert!(first.is_some(), "the first drain must return the record");

    let (rc, second) = take_error(0);
    assert_eq!(rc, XN_OK, "an empty channel is XN_OK, not an error code");
    assert_eq!(
        second, None,
        "the record was taken, not copied; a second drain must be empty"
    );
}

/// Two live handles must not be able to see or clobber each other's
/// record. This is the test the per-handle storage exists for: with one
/// process-wide `static LAST_ERROR`, handle B's failure would overwrite
/// handle A's record and A's caller would debug B's document.
///
/// Each handle is made to fail with a kind string unique to it, so the
/// records are told apart by content rather than by mere presence.
#[test]
fn two_handles_do_not_clobber_each_others_last_error() {
    let (_a_bytes, a) = open_fixture("three-slides.pptx");
    let (_b_bytes, b) = open_fixture("minimal.pptx");

    assert_eq!(failing_query(a, "kind_unique_to_handle_a"), XN_E_QUERY);
    assert_eq!(failing_query(b, "kind_unique_to_handle_b"), XN_E_QUERY);

    let (rc_a, record_a) = take_error(a);
    assert_eq!(rc_a, XN_OK);
    let record_a = record_a.expect("handle A must have its own record");
    let (rc_b, record_b) = take_error(b);
    assert_eq!(rc_b, XN_OK);
    let record_b = record_b.expect("handle B must have its own record");

    assert!(
        record_a.contains("kind_unique_to_handle_a"),
        "handle A's record must describe handle A's failure, got: {record_a}"
    );
    assert!(
        !record_a.contains("kind_unique_to_handle_b"),
        "handle A's record must not carry handle B's failure, got: {record_a}"
    );
    assert!(
        record_b.contains("kind_unique_to_handle_b"),
        "handle B's record must describe handle B's failure, got: {record_b}"
    );
    assert!(
        !record_b.contains("kind_unique_to_handle_a"),
        "handle B's record must not carry handle A's failure, got: {record_b}"
    );

    assert_eq!(xn_close(a), XN_OK);
    assert_eq!(xn_close(b), XN_OK);
}

/// Draining one handle must not drain another's. The two storages are
/// separate allocations, so this should be structurally impossible — but
/// "structurally impossible" is exactly the kind of claim that stops being
/// true when somebody refactors the storage into one shared map keyed by
/// handle and gets the key wrong.
#[test]
fn draining_one_handle_leaves_the_other_handles_record_in_place() {
    let (_a_bytes, a) = open_fixture("minimal.pptx");
    let (_b_bytes, b) = open_fixture("minimal.pptx");

    assert_eq!(failing_query(a, "drain_isolation_a"), XN_E_QUERY);
    assert_eq!(failing_query(b, "drain_isolation_b"), XN_E_QUERY);

    let (_, record_a) = take_error(a);
    assert!(record_a.is_some(), "A's record must be there to drain");
    let (_, again_a) = take_error(a);
    assert_eq!(again_a, None, "A's channel is now empty");

    let (_, record_b) = take_error(b);
    assert!(
        record_b.is_some_and(|r| r.contains("drain_isolation_b")),
        "draining A must not have drained B"
    );

    assert_eq!(xn_close(a), XN_OK);
    assert_eq!(xn_close(b), XN_OK);
}

/// A closed handle's record must not survive into whatever document next
/// occupies that slot. The registry has a fixed 256-slot table and reuses
/// slots, so without the clear in `registry::release` a document could
/// open, drain, and read the *previous* document's `stage` and `message`.
///
/// The test cannot pin which slot gets reused (other tests in this binary
/// run concurrently), so it proves the property the way a caller would
/// experience it: a freshly opened handle always starts with an empty
/// channel, even right after a handle that died holding a record.
#[test]
fn a_closed_handles_record_does_not_leak_into_the_next_document() {
    let (_bytes, first) = open_fixture("minimal.pptx");
    assert_eq!(
        failing_query(first, "leak_probe_from_first_document"),
        XN_E_QUERY
    );
    // Close WITHOUT draining: the record is still parked in the slot.
    assert_eq!(xn_close(first), XN_OK);

    let (_bytes2, second) = open_fixture("minimal.pptx");
    let (rc, record) = take_error(second);
    assert_eq!(rc, XN_OK);
    assert_eq!(
        record, None,
        "a newly opened handle must start with an empty error channel; a \
         record here means a reused slot leaked the previous document's \
         diagnostics into this one"
    );
    assert_eq!(xn_close(second), XN_OK);
}

/// A stale handle cannot be asked for its record: the slot is gone, so
/// `E_INVALID_HANDLE` is the only honest answer. The record for the failed
/// call that produced it lives in the thread channel, reachable with
/// handle 0 — which is what the second half asserts, because
/// "`E_INVALID_HANDLE` and the diagnostic is unreachable" would be a real
/// dead end for a caller.
#[test]
fn take_last_error_on_a_stale_handle_is_invalid_handle_and_the_reason_is_in_the_thread_channel() {
    let (_bytes, handle) = open_fixture("minimal.pptx");
    assert_eq!(xn_close(handle), XN_OK);

    // Drain the thread channel first so what we read below is provably
    // produced by the call under test.
    let _ = take_error(0);

    let rc = failing_query(handle, "anything");
    assert_eq!(
        rc, XN_E_INVALID_HANDLE,
        "a closed handle must not serve calls"
    );

    let (rc, record) = take_error(handle);
    assert_eq!(
        rc, XN_E_INVALID_HANDLE,
        "asking a dead handle for its record must fail the same way as any \
         other call on it"
    );
    assert_eq!(record, None);

    let (rc, record) = take_error(0);
    assert_eq!(rc, XN_OK);
    let record = record.expect("the boundary must park the handle failure thread-locally");
    assert!(
        record.contains(r#""code":14"#) && record.contains(r#""name":"E_INVALID_HANDLE""#),
        "the thread channel must explain the invalid handle, got: {record}"
    );
}

/// Boundary precondition failures are records too. Before this run a null
/// pointer produced a bare `1` with nothing behind it; the whole point of
/// this slice is that `rc != 0` now has a *why* attached, including for
/// the errors this crate raises itself rather than getting from the
/// engine.
#[test]
fn a_null_pointer_precondition_failure_parks_a_record_naming_the_argument() {
    let _ = take_error(0);

    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    let rc = unsafe { xn_open(core::ptr::null(), 1, opts.as_ptr(), &mut handle) };
    assert_eq!(rc, XN_E_INVALID_ARG);

    let (rc, record) = take_error(0);
    assert_eq!(rc, XN_OK);
    let record = record.expect("a null-pointer rejection must park a record");
    assert!(
        record.contains(r#""code":1"#) && record.contains(r#""name":"E_INVALID_ARG""#),
        "got: {record}"
    );
    assert!(
        record.contains("blobs"),
        "the record must name the offending argument, got: {record}"
    );
    assert!(
        record.contains(r#""stage":"open""#),
        "the record must name the stage, got: {record}"
    );
}

/// `xn_take_last_error` with a null out-parameter must fail WITHOUT
/// consuming the record. Clobbering the channel here would destroy the
/// very thing the caller was trying to read, and the caller — who just
/// made a coding error — would have no second chance to read it.
#[test]
fn take_last_error_with_a_null_out_buffer_does_not_consume_the_record() {
    assert_eq!(open_failure(), XN_E_NOT_OPC);

    let rc = unsafe { xn_take_last_error(0, core::ptr::null_mut()) };
    assert_eq!(rc, XN_E_INVALID_ARG);

    let (rc, record) = take_error(0);
    assert_eq!(rc, XN_OK);
    assert!(
        record.is_some_and(|r| r.contains(r#""code":2"#)),
        "the failed drain must have left the record intact for a correct \
         second attempt"
    );
}

/// App L C.3's precondition order ("zeroing of out-buffers") applies to
/// this symbol too: the out-buffer is cleared before any work, so a
/// caller reusing one `XnBuf` variable never sees a pointer from a
/// previous successful drain after an empty one.
#[test]
fn take_last_error_zeroes_a_reused_out_buffer_when_there_is_nothing_to_report() {
    let _ = take_error(0);

    let mut buf = poisoned_out_buf();
    let rc = unsafe { xn_take_last_error(0, &mut buf) };
    assert_eq!(rc, XN_OK);
    assert!(
        buf.ptr.is_null() && buf.len == 0 && buf.cap == 0,
        "an empty drain must leave the header's `{{0}}` buffer, not the \
         caller's poison; got ptr={:?} len={} cap={}",
        buf.ptr,
        buf.len,
        buf.cap
    );
    // Freeing the zeroed buffer is the header's documented no-op.
    unsafe { xn_free_buf(buf) };
}

// ---------------------------------------------------------------------
// xn_get_library_info / xn_version: the C.13 handshake
// ---------------------------------------------------------------------

/// The pre-open handshake, called the way a `dlopen`ing client calls it:
/// before any document exists. Pins the exact field order (C.13 consumers
/// parse this) and the two version facts a client negotiates on.
#[test]
fn get_library_info_returns_the_c13_handshake_payload() {
    let mut buf = poisoned_out_buf();
    let rc = unsafe { xn_get_library_info(&mut buf) };
    assert_eq!(rc, XN_OK);
    assert!(!buf.ptr.is_null(), "a successful call must fill ptr");

    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    let json = core::str::from_utf8(bytes)
        .expect("handshake is UTF-8 JSON")
        .to_string();
    unsafe { xn_free_buf(buf) };

    assert!(
        json.starts_with(r#"{"info_version":"0.1","api":{"major":0,"minor":1},"engine":"#),
        "handshake must lead with its shape version and App L C.7's \
         XN_API_MAJOR/MINOR, got: {json}"
    );
    assert!(
        json.contains(r#""open_handles":"#),
        "SPEC-07 names open_handles the handle-leak observable, got: {json}"
    );
    assert!(
        json.ends_with('}'),
        "must be a closed JSON object, got: {json}"
    );
}

/// `open_handles` is the one mutable field in the payload
/// (`specs/spec07.tex:138`), so it must actually move. Asserted as a
/// self-caused DELTA rather than an absolute count, because other tests in
/// this binary hold handles concurrently.
#[test]
fn get_library_info_open_handles_tracks_live_handles() {
    let before = read_open_handles();

    let (_b1, h1) = open_fixture("minimal.pptx");
    let (_b2, h2) = open_fixture("minimal.pptx");
    let with_two = read_open_handles();
    assert!(
        with_two >= before + 2,
        "opening two handles must raise open_handles by at least 2 \
         (before={before}, with_two={with_two})"
    );

    assert_eq!(xn_close(h1), XN_OK);
    assert_eq!(xn_close(h2), XN_OK);
    let after = read_open_handles();
    assert!(
        after <= with_two - 2,
        "closing both handles must lower open_handles by at least 2 \
         (with_two={with_two}, after={after})"
    );
}

/// Read just the `open_handles` number out of the handshake payload.
fn read_open_handles() -> u64 {
    let mut buf = poisoned_out_buf();
    let rc = unsafe { xn_get_library_info(&mut buf) };
    assert_eq!(rc, XN_OK);
    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    let json = core::str::from_utf8(bytes).expect("UTF-8").to_string();
    unsafe { xn_free_buf(buf) };

    let key = r#""open_handles":"#;
    let start = json.find(key).expect("payload must carry open_handles") + key.len();
    let rest = &json[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end]
        .parse()
        .expect("open_handles must be an integer")
}

/// A null out-parameter is `E_INVALID_ARG`, like every other symbol at
/// this boundary.
#[test]
fn get_library_info_rejects_a_null_out_buffer() {
    let rc = unsafe { xn_get_library_info(core::ptr::null_mut()) };
    assert_eq!(rc, XN_E_INVALID_ARG);
}

/// C.7's `const char* xn_version(void)`: a static, NUL-terminated semver
/// string that must never be freed, and must agree with the `engine`
/// field of the richer handshake — two symbols reporting two different
/// engine versions would be the exact drift C.13 exists to prevent.
#[test]
fn xn_version_is_a_static_semver_string_agreeing_with_the_handshake() {
    let ptr = xn_version();
    assert!(!ptr.is_null());
    let version = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("version must be UTF-8");
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        version.split('.').count(),
        3,
        "C.7 documents this as an engine semver (\"0.1.0\"), got {version}"
    );

    // Calling twice must return the same pointer: it addresses static
    // read-only data, so a caller may cache it for the library's lifetime.
    assert_eq!(ptr, xn_version(), "xn_version must return static storage");

    let mut buf = poisoned_out_buf();
    assert_eq!(unsafe { xn_get_library_info(&mut buf) }, XN_OK);
    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    let json = core::str::from_utf8(bytes).expect("UTF-8").to_string();
    unsafe { xn_free_buf(buf) };
    assert!(
        json.contains(&format!(r#""engine":"{version}""#)),
        "xn_version and the handshake's `engine` field must not drift; \
         version={version} json={json}"
    );
}
