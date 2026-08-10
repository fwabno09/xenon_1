//! The `extern "C"` surface itself: App L C.3/C.7's frozen fourteen symbols,
//! of which **four** exist in this slice — `xn_open`, `xn_model_view`,
//! `xn_free_buf`, `xn_close`. See [`crate`]'s own module doc comment for the
//! ten that do not, and why these four were picked first.
//!
//! # The one `unsafe` module in the workspace
//! SPEC-07 §"C FFI": "the FFI crate is the workspace's only `unsafe`". The
//! root `Cargo.toml`'s `[workspace.lints.rust] unsafe_code = "forbid"` cannot
//! be relaxed by any in-source attribute (that is what `forbid` means), so
//! `crates/xenon-ffi/Cargo.toml` deliberately stops inheriting the workspace
//! lints table and restates it with `unsafe_code = "allow"` — see that
//! manifest's own comment. `crate`'s root then re-applies
//! `#![deny(unsafe_code)]`, and *only this module* carries the
//! `#[allow(unsafe_code)]` opt-out, so `unsafe` outside `abi.rs` still fails
//! the build and the opt-out is a single greppable line rather than a
//! workspace-wide relaxation.
//!
//! # The entry-point template
//! App L C.3 fixes the order of every entry point's preconditions, and every
//! symbol below follows it literally: **pointer null checks -> zero the
//! out-buffers -> handle validation -> UTF-8 validation of `const char*`
//! arguments -> `catch_unwind` around the body**. Out-buffers are zeroed
//! before anything can fail, which is how API-REQ-21's "the callee guarantees
//! `{NULL,0,0}` on every failure path" is made true by construction rather
//! than by remembering to write it on each error return.
//!
//! # What a caller loses today
//! Only the `i32` catalog code crosses the boundary. Every failure below
//! builds a full API-REQ-27 error record internally, and every one of those
//! records is currently discarded, because `xn_take_last_error` — the symbol
//! that drains them — is not in this slice. A C caller therefore sees
//! `E_INVALID_ARG` but not *which* argument. That is the single most
//! valuable next symbol to add.

use std::ffi::CStr;
use std::os::raw::c_char;
use std::ptr;

use xenon_core::engine::Blob;
use xenon_core::error::XnCode;

use crate::registry::{self, XnHandle};

/// API-REQ-28's own attachment ceilings, restated here because they must be
/// checked *before* a raw pointer + length is turned into a slice, not after.
/// `xenon_core::engine`'s `validate_blobs` enforces the same two numbers on
/// the safe side; the duplication is deliberate (a bound cannot be checked
/// after the slice it bounds already exists) and its limits are spelled out
/// in this module's `abi_attachment_ceilings_pin_the_api_req_28_numbers`
/// test.
const MAX_ATTACHMENTS: usize = 64;
const MAX_ATTACHMENT_NAME_LEN: usize = 256;

/// App L C.7's `typedef struct { uint8_t* ptr; size_t len; size_t cap; }
/// XnBuf` — a callee-allocated output buffer (API-REQ-21).
///
/// Ownership contract, verbatim from API-REQ-21: freed **only** by
/// [`xn_free_buf`]; valid until freed, independently of later calls and of
/// [`xn_close`]; freeable from any thread; `{NULL,0,0}` on every failure
/// path; freeing a zeroed buffer is a no-op; double-freeing a live buffer is
/// documented undefined caller misuse.
///
/// `cap` is documented "opaque to callers" in the header and really is: it is
/// the `Vec` capacity the allocation was made with, and [`xn_free_buf`] needs
/// exactly it (and nothing else) to deallocate correctly.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XnBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl XnBuf {
    /// The `{NULL,0,0}` every failure path must produce, and the value
    /// [`xn_free_buf`] treats as a no-op.
    #[must_use]
    pub const fn empty() -> Self {
        XnBuf {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }

    /// Hand a Rust-allocated `Vec<u8>` to the caller as an [`XnBuf`], leaking
    /// it deliberately: ownership has moved across the ABI and comes back
    /// only through [`xn_free_buf`].
    ///
    /// A zero-capacity `Vec` never allocated, and its pointer is a dangling
    /// alignment-only sentinel — handing that out would give the caller a
    /// non-NULL pointer with nothing behind it, so it collapses to
    /// [`XnBuf::empty`] instead. Success is still distinguishable from
    /// failure by the returned `i32`, which is the contract's own
    /// discriminator; the buffer is not.
    fn from_vec(mut v: Vec<u8>) -> Self {
        if v.capacity() == 0 {
            return XnBuf::empty();
        }
        let buf = XnBuf {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        buf
    }
}

/// App L C.7's `typedef struct { const char* name; size_t name_len; const
/// uint8_t* bytes; size_t len; } XnBlob` — API-REQ-28's named byte
/// attachment, caller-owned and never retained past the call.
///
/// `name` is **length-delimited, not NUL-terminated**: SPEC-07 §"Security"
/// requires "attachment names length-delimited (no NUL scanning of untrusted
/// memory)", so [`xn_open`] reads exactly `name_len` bytes and never searches
/// for a terminator. An embedded NUL inside those bytes is `E_INVALID_ARG`,
/// per the same section's embedded-NUL rejection rule.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XnBlob {
    pub name: *const c_char,
    pub name_len: usize,
    pub bytes: *const u8,
    pub len: usize,
}

/// `XN_OK`. Spelled out rather than reached through `XnCode::Ok.as_i32()` at
/// each site so the success return of every symbol below reads like the C
/// header it implements.
const XN_OK: i32 = 0;

/// App L C.3 `int32_t xn_open(const XnBlob* blobs, size_t n_blobs, const
/// char* opts_json, XnHandle* out)`.
///
/// Opens a package from caller-owned byte attachments and parks the resulting
/// engine in a registry slot, writing that slot's packed handle to `*out`.
/// Returns `XN_OK` (0) or a frozen-catalog code (API-REQ-25).
///
/// `*out` is set to 0 before anything can fail, so a caller that ignores the
/// return code still cannot mistake an uninitialized stack value for a live
/// handle. The reserved value 0 is never a valid handle
/// (`registry::Slot::new`'s doc comment).
///
/// # Safety
/// The caller must guarantee **all** of the following. Every one of them is a
/// precondition this function cannot check, which is why the function is
/// `unsafe`; everything it *can* check (null pointers, counts, lengths, UTF-8,
/// embedded NULs) it checks and reports as `E_INVALID_ARG`.
/// * `out` is either NULL (reported as `E_INVALID_ARG`) or a valid, aligned,
///   writable `XnHandle`.
/// * `blobs` is either NULL (reported as `E_INVALID_ARG`) or points to
///   `n_blobs` consecutive initialized `XnBlob` values.
/// * For each `XnBlob`: `name` points to `name_len` readable bytes and
///   `bytes` points to `len` readable bytes; a NULL pointer in either field
///   is reported as `E_INVALID_ARG` rather than dereferenced.
/// * `opts_json` is either NULL (reported as `E_INVALID_ARG`) or a
///   NUL-terminated C string.
/// * All of the above stay valid and unmutated for the duration of the call.
///   Nothing is retained afterwards: the engine copies what it keeps, so the
///   caller may free every input the moment this function returns.
#[no_mangle]
pub unsafe extern "C" fn xn_open(
    blobs: *const XnBlob,
    n_blobs: usize,
    opts_json: *const c_char,
    out: *mut XnHandle,
) -> i32 {
    if out.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `out` is non-null, and the caller's contract above requires it
    // to be a valid, aligned, writable `XnHandle`. Written before any other
    // failure can occur so no error path can leave a stale value behind.
    unsafe { *out = 0 };

    if blobs.is_null() || opts_json.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // Checked before the slice is formed, not after: `from_raw_parts` itself
    // has a "total size <= isize::MAX" precondition, and API-REQ-28's own
    // 64-attachment ceiling is a tighter bound that is also the right error.
    if n_blobs == 0 || n_blobs > MAX_ATTACHMENTS {
        return XnCode::InvalidArg.as_i32();
    }

    // SAFETY: `blobs` is non-null and `n_blobs` is in 1..=64, so the total
    // size is far below `isize::MAX`; the caller's contract requires
    // `n_blobs` consecutive initialized `XnBlob`s at that address, valid for
    // the duration of this call. `XnBlob` is `repr(C)` and `Copy`, so the
    // slice is a plain read of caller memory with no aliasing obligations.
    let raw = unsafe { std::slice::from_raw_parts(blobs, n_blobs) };

    // SAFETY: `opts_json` is non-null and the caller's contract requires a
    // NUL-terminated C string there, valid for the duration of this call.
    let opts_json = match unsafe { CStr::from_ptr(opts_json) }.to_str() {
        Ok(s) => s,
        Err(_) => return XnCode::InvalidArg.as_i32(),
    };

    let mut decoded: Vec<Blob<'_>> = Vec::with_capacity(raw.len());
    for blob in raw {
        if blob.name.is_null() || blob.bytes.is_null() {
            return XnCode::InvalidArg.as_i32();
        }
        // Same ordering rule as `n_blobs` above: bound the length before
        // forming the slice. API-REQ-28's 256-byte name ceiling does that job
        // here; the byte payload has no such grammar ceiling, so it gets the
        // `isize::MAX` bound `from_raw_parts` itself requires.
        if blob.name_len == 0 || blob.name_len > MAX_ATTACHMENT_NAME_LEN {
            return XnCode::InvalidArg.as_i32();
        }
        if blob.len > isize::MAX as usize {
            return XnCode::InvalidArg.as_i32();
        }
        // SAFETY: `blob.name` is non-null and the caller's contract requires
        // `name_len` readable bytes there. `c_char` and `u8` have the same
        // size and alignment on every platform Rust supports, so the cast is
        // a signedness reinterpretation only. Length-delimited, never scanned
        // for a terminator (SPEC-07 §Security).
        let name_bytes =
            unsafe { std::slice::from_raw_parts(blob.name.cast::<u8>(), blob.name_len) };
        if name_bytes.contains(&0) {
            return XnCode::InvalidArg.as_i32();
        }
        let name = match std::str::from_utf8(name_bytes) {
            Ok(s) => s,
            Err(_) => return XnCode::InvalidArg.as_i32(),
        };
        // SAFETY: `blob.bytes` is non-null, `blob.len` is bounded by
        // `isize::MAX` above, and the caller's contract requires `len`
        // readable bytes there for the duration of this call.
        let bytes = unsafe { std::slice::from_raw_parts(blob.bytes, blob.len) };
        decoded.push(Blob { name, bytes });
    }

    match registry::open_handle(&decoded, opts_json) {
        Ok(handle) => {
            // SAFETY: same `out` this function already wrote 0 to above.
            unsafe { *out = handle };
            XN_OK
        }
        Err(e) => e.code(),
    }
}

/// App L C.3 `int32_t xn_model_view(XnHandle h, const char* query_json,
/// XnBuf* out)`.
///
/// Answers an API-REQ-4/5 ModelView query and writes the response JSON into a
/// callee-allocated buffer the caller must release with [`xn_free_buf`].
/// Returns `XN_OK` (0) or a frozen-catalog code.
///
/// This is the symbol that gives C callers real document data: App L C.3's
/// own parenthetical routes `slide_size`, `version`, and `schema_versions`
/// through `model_view`'s read-only `"meta"` kind, so `"meta"` alone covers
/// three of the capabilities the parity suite asserts. Which kinds actually
/// answer today is `xenon_core::engine::Engine::model_view`'s business, not
/// this symbol's — an unimplemented kind arrives here as a perfectly ordinary
/// `E_QUERY` and leaves the handle valid.
///
/// # Safety
/// * `out` is either NULL (reported as `E_INVALID_ARG`) or a valid, aligned,
///   writable `XnBuf`. It is overwritten with `{NULL,0,0}` before anything
///   else can fail, so the caller's buffer is never left holding a stale
///   pointer on an error path — and any buffer the caller had stored there
///   *before* the call is leaked, not freed (API-REQ-21: "callers
///   zero-initialize out-buffers").
/// * `query_json` is either NULL (reported as `E_INVALID_ARG`) or a
///   NUL-terminated C string, valid for the duration of the call.
/// * `h` may be any `u64`: an unknown, stale, or already-closed handle is
///   `E_INVALID_HANDLE` by generation compare, never a dereference.
#[no_mangle]
pub unsafe extern "C" fn xn_model_view(
    h: XnHandle,
    query_json: *const c_char,
    out: *mut XnBuf,
) -> i32 {
    if out.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `out` is non-null and the caller's contract requires a valid,
    // aligned, writable `XnBuf`. API-REQ-21's `{NULL,0,0}`-on-failure
    // guarantee is established here, before any other failure is reachable.
    unsafe { *out = XnBuf::empty() };

    if query_json.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `query_json` is non-null and the caller's contract requires a
    // NUL-terminated C string there, valid for the duration of this call.
    let query_json = match unsafe { CStr::from_ptr(query_json) }.to_str() {
        Ok(s) => s,
        Err(_) => return XnCode::InvalidArg.as_i32(),
    };

    match registry::with_engine(h, "model_view", |engine| engine.model_view(query_json)) {
        Ok(json) => {
            let buf = XnBuf::from_vec(json.into_bytes());
            // SAFETY: same `out` this function already wrote `{NULL,0,0}` to.
            unsafe { *out = buf };
            XN_OK
        }
        Err(e) => e.code(),
    }
}

/// App L C.3 `void xn_free_buf(XnBuf b)` — the *only* way to release a buffer
/// this library produced (API-REQ-21).
///
/// A zeroed buffer is a no-op, which is what makes unconditional cleanup
/// (`xn_free_buf(buf);` after a call whose success the caller did not branch
/// on) correct: every failure path already left `{NULL,0,0}` there.
///
/// Deallocation is driven by `cap` alone, and the buffer is reconstructed
/// with length 0. `u8` has no drop glue, so length contributes nothing to
/// freeing the allocation — ignoring it means a caller who corrupted `len`
/// (say, by shrinking it after reading part of the buffer, a natural-looking
/// mistake) still gets a correct deallocation instead of undefined behavior.
///
/// # Safety
/// `buf` must be either `{NULL,0,0}` or, field-for-field, a buffer this
/// library returned and has not yet freed. Double-freeing a live buffer, or
/// passing a buffer whose `ptr`/`cap` the caller altered, is undefined caller
/// misuse — API-REQ-21 documents it as such and deliberately does not make it
/// detectable. The buffer may be freed from any thread and at any time,
/// including after [`xn_close`] retired the handle it came from.
#[no_mangle]
pub unsafe extern "C" fn xn_free_buf(buf: XnBuf) {
    if buf.ptr.is_null() || buf.cap == 0 {
        return;
    }
    // SAFETY: by the contract above, `ptr`/`cap` are exactly what
    // `XnBuf::from_vec` produced from a `Vec<u8>` allocated by this library's
    // global allocator and not yet freed. Rebuilding with length 0 is sound
    // for any `len <= cap` the caller might have left behind (see the doc
    // comment) because `u8` needs no drop glue; the `Vec` then deallocates
    // `cap` bytes, exactly what was allocated.
    drop(unsafe { Vec::from_raw_parts(buf.ptr, 0, buf.cap) });
}

/// App L C.3 `int32_t xn_close(XnHandle h)` — drops the engine, retires every
/// handle value ever issued for its slot, and marks the slot reusable.
///
/// Returns `XN_OK` on the first close and `E_INVALID_HANDLE` afterwards, so
/// teardown code may call it unconditionally (App L C.6.8). Buffers this
/// handle produced stay valid after it: they are freed by [`xn_free_buf`] and
/// nothing else (API-REQ-21).
///
/// Takes no pointers, so unlike its neighbours it is a safe `extern "C"`
/// function: any `u64` is a defined input, and an unknown or stale one is
/// `E_INVALID_HANDLE` by generation compare.
///
/// Not implemented in this slice: the cancel-and-bounded-wait an in-flight
/// operation would need. A `BUSY` slot returns `E_BUSY` — see
/// `crate::registry`'s module doc comment.
#[no_mangle]
pub extern "C" fn xn_close(h: XnHandle) -> i32 {
    match registry::close_handle(h) {
        Ok(()) => XN_OK,
        Err(e) => e.code(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::fs;
    use std::path::PathBuf;

    fn corpus_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    /// Build the exact `XnBlob` a C caller would: a length-delimited name and
    /// a caller-owned byte payload. The `CString`/slice must outlive the
    /// `XnBlob`, which is the same obligation the C caller has.
    fn blob_of(name: &CString, bytes: &[u8]) -> XnBlob {
        XnBlob {
            name: name.as_ptr(),
            name_len: name.as_bytes().len(),
            bytes: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    /// Read an `XnBuf` back the way a C caller would: `ptr` + `len`.
    fn buf_bytes(buf: &XnBuf) -> Vec<u8> {
        assert!(!buf.ptr.is_null(), "buffer must be non-NULL to be read");
        unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec()
    }

    /// `xn_open` a real fixture exactly as C would, returning the handle. The
    /// fixture bytes are a local `Vec` that dies at the end of this function:
    /// API-REQ-28's "caller-owned; never retained" is what makes that
    /// correct, and this helper's shape is the proof it holds — every test
    /// below queries its handle after the input buffer is gone.
    fn open_fixture(fixture: &str) -> XnHandle {
        let bytes = fs::read(corpus_path(fixture)).expect("read fixture");
        let name = CString::new("document").unwrap();
        let opts = CString::new("{}").unwrap();
        let blob = blob_of(&name, &bytes);
        let mut handle: XnHandle = 0;
        let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
        assert_eq!(rc, XN_OK, "xn_open on {fixture} must succeed");
        assert_ne!(handle, 0, "a live handle is never the reserved value 0");
        handle
    }

    /// The spine, end to end, on a real `.pptx`: every call constructed the
    /// way a C caller constructs it (raw pointers, NUL-terminated option and
    /// query strings, an out-param handle, a callee-allocated buffer read
    /// back through `ptr`/`len`, then released through `xn_free_buf`).
    ///
    /// The JSON is compared byte-for-byte, not by substring, so this pins
    /// that real document data — the fixture's true slide count and its real
    /// `p:sldSz` EMU dimensions — crossed the ABI, not a placeholder.
    #[test]
    fn c_abi_open_model_view_free_close_round_trip_on_a_real_pptx() {
        let handle = open_fixture("three-slides.pptx");

        let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
        let mut buf = XnBuf::empty();
        let rc = unsafe { xn_model_view(handle, query.as_ptr(), &mut buf) };
        assert_eq!(rc, XN_OK, "meta query on a live handle must succeed");
        assert!(buf.cap >= buf.len, "capacity must cover length");
        assert_eq!(
            String::from_utf8(buf_bytes(&buf)).expect("response is UTF-8"),
            r#"{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
        );
        unsafe { xn_free_buf(buf) };

        assert_eq!(xn_close(handle), XN_OK, "first close succeeds");
    }

    /// Same spine on a second fixture with a different slide count, so the
    /// `slide_count` above cannot be a constant that happens to be right
    /// once, and two *concurrently open* handles are proven not to overwrite
    /// each other's slot: the three-slide handle is re-queried *after* the
    /// one-slide handle opened, and must still report 3.
    #[test]
    fn c_abi_two_live_handles_keep_their_own_documents() {
        let three = open_fixture("three-slides.pptx");
        let one = open_fixture("one-title.pptx");
        assert_ne!(three, one, "two live handles must be distinct");

        let query = CString::new(r#"{"kind":"meta"}"#).unwrap();

        let mut buf_one = XnBuf::empty();
        assert_eq!(
            unsafe { xn_model_view(one, query.as_ptr(), &mut buf_one) },
            XN_OK
        );
        let json_one = String::from_utf8(buf_bytes(&buf_one)).unwrap();
        unsafe { xn_free_buf(buf_one) };
        assert!(
            json_one.contains(r#""slide_count":1"#),
            "one-title.pptx must report 1 slide, got {json_one}"
        );

        // Re-query the FIRST handle after the second one opened: an
        // overwriting registry (one shared engine cell, or a slot index that
        // did not actually vary) would answer 1 here.
        let mut buf_three = XnBuf::empty();
        assert_eq!(
            unsafe { xn_model_view(three, query.as_ptr(), &mut buf_three) },
            XN_OK
        );
        let json_three = String::from_utf8(buf_bytes(&buf_three)).unwrap();
        unsafe { xn_free_buf(buf_three) };
        assert!(
            json_three.contains(r#""slide_count":3"#),
            "the three-slide handle must be unaffected by a later open, got {json_three}"
        );

        assert_eq!(xn_close(three), XN_OK);
        assert_eq!(xn_close(one), XN_OK);
    }

    /// API-REQ-24's defined failures: use-after-close, double-close, and the
    /// slot-reuse ABA case. The retired handle must fail the generation
    /// compare *even though its slot may already be live again under a new
    /// handle* — which is the entire reason handles carry a generation
    /// instead of being bare indices.
    #[test]
    fn c_abi_closed_handle_is_retired_and_survives_slot_reuse() {
        let handle = open_fixture("three-slides.pptx");
        assert_eq!(xn_close(handle), XN_OK, "first close succeeds");

        // Reopen: this may or may not land on the same slot (other tests run
        // concurrently), but either way the retired handle must stay dead.
        let reopened = open_fixture("three-slides.pptx");
        assert_ne!(
            reopened, handle,
            "a reissued handle must never equal a retired one"
        );

        let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
        let mut buf = XnBuf::empty();
        let rc = unsafe { xn_model_view(handle, query.as_ptr(), &mut buf) };
        assert_eq!(
            rc,
            XnCode::InvalidHandle.as_i32(),
            "use-after-close must be E_INVALID_HANDLE"
        );
        assert!(
            buf.ptr.is_null() && buf.len == 0 && buf.cap == 0,
            "a failure path must leave {{NULL,0,0}}"
        );
        assert_eq!(
            xn_close(handle),
            XnCode::InvalidHandle.as_i32(),
            "double close is defined and harmless"
        );

        // The freshly reissued handle is unaffected by any of that.
        let mut buf2 = XnBuf::empty();
        assert_eq!(
            unsafe { xn_model_view(reopened, query.as_ptr(), &mut buf2) },
            XN_OK
        );
        unsafe { xn_free_buf(buf2) };
        assert_eq!(xn_close(reopened), XN_OK);
    }

    /// API-REQ-21's `{NULL,0,0}`-on-every-failure-path guarantee, checked on
    /// a *live* handle with a bad query (so the failure comes from the engine
    /// body, past every precondition) and with the out-buffer pre-filled with
    /// a non-NULL sentinel the callee must overwrite.
    #[test]
    fn c_abi_failure_path_zeroes_the_out_buffer_even_when_prefilled() {
        let handle = open_fixture("minimal.pptx");
        let mut sentinel: u8 = 0xAB;
        let mut buf = XnBuf {
            ptr: &raw mut sentinel,
            len: 999,
            cap: 999,
        };

        let query = CString::new(r#"{"kind":"bogus"}"#).unwrap();
        let rc = unsafe { xn_model_view(handle, query.as_ptr(), &mut buf) };
        assert_eq!(rc, XnCode::Query.as_i32(), "unknown kind is E_QUERY");
        assert!(buf.ptr.is_null(), "ptr must be NULL on a failure path");
        assert_eq!(buf.len, 0);
        assert_eq!(buf.cap, 0);
        assert_eq!(
            sentinel, 0xAB,
            "the callee must not write through a stale ptr"
        );

        // API-REQ-25: every code except E_INTERNAL leaves the handle valid.
        let good = CString::new(r#"{"kind":"meta"}"#).unwrap();
        let mut buf2 = XnBuf::empty();
        assert_eq!(
            unsafe { xn_model_view(handle, good.as_ptr(), &mut buf2) },
            XN_OK,
            "E_QUERY must leave the handle usable"
        );
        unsafe { xn_free_buf(buf2) };
        assert_eq!(xn_close(handle), XN_OK);
    }

    /// Null-pointer defense across the whole surface, plus API-REQ-21's
    /// "freeing a zeroed buffer is a no-op". None of these may dereference
    /// anything; all report `E_INVALID_ARG`.
    #[test]
    fn c_abi_null_arguments_are_rejected_not_dereferenced() {
        let opts = CString::new("{}").unwrap();
        let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let name = CString::new("document").unwrap();
        let blob = blob_of(&name, &bytes);
        let invalid_arg = XnCode::InvalidArg.as_i32();

        // xn_open: NULL out, NULL blobs, NULL opts, zero count.
        assert_eq!(
            unsafe { xn_open(&blob, 1, opts.as_ptr(), ptr::null_mut()) },
            invalid_arg
        );
        let mut handle: XnHandle = 12345;
        assert_eq!(
            unsafe { xn_open(ptr::null(), 1, opts.as_ptr(), &mut handle) },
            invalid_arg
        );
        assert_eq!(handle, 0, "xn_open zeroes *out before it can fail");
        handle = 12345;
        assert_eq!(
            unsafe { xn_open(&blob, 1, ptr::null(), &mut handle) },
            invalid_arg
        );
        assert_eq!(handle, 0);
        assert_eq!(
            unsafe { xn_open(&blob, 0, opts.as_ptr(), &mut handle) },
            invalid_arg
        );

        // xn_model_view: NULL out and NULL query (handle need not be live —
        // App L C.3 orders null checks *before* handle validation).
        assert_eq!(
            unsafe { xn_model_view(1, query.as_ptr(), ptr::null_mut()) },
            invalid_arg
        );
        let mut buf = XnBuf::empty();
        assert_eq!(
            unsafe { xn_model_view(1, ptr::null(), &mut buf) },
            invalid_arg
        );
        assert!(buf.ptr.is_null() && buf.len == 0 && buf.cap == 0);

        // xn_free_buf on a zeroed buffer is a no-op, not a crash.
        unsafe { xn_free_buf(XnBuf::empty()) };
    }

    /// `xn_open` with a valid `document` blob plus one *extra* attachment
    /// whose length-delimited name is `raw_name`.
    ///
    /// The extra-attachment position is the load-bearing part of the setup
    /// and was arrived at the hard way. A malformed name on `blobs[0]` proves
    /// nothing about this module's own name checks: `blobs[0]` must be
    /// literally `"document"`, so *any* other byte string is rejected by
    /// `xenon_core::engine`'s `validate_blobs` a moment later, with the same
    /// `E_INVALID_ARG`. Deleting this module's embedded-NUL check and
    /// re-running such a test leaves it green — a worthless test. On a
    /// *second* attachment, API-REQ-28's grammar accepts any non-empty,
    /// unique, <=256-byte UTF-8 name, so the engine would happily open the
    /// package and the difference is directly observable as a live handle.
    fn open_with_extra_attachment_named(raw_name: &[u8]) -> (i32, XnHandle) {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let doc_name = CString::new("document").unwrap();
        let extra_payload: &[u8] = b"not really a font, but non-empty";
        let blobs = [
            blob_of(&doc_name, &bytes),
            XnBlob {
                name: raw_name.as_ptr().cast::<c_char>(),
                name_len: raw_name.len(),
                bytes: extra_payload.as_ptr(),
                len: extra_payload.len(),
            },
        ];
        let opts = CString::new("{}").unwrap();
        let mut handle: XnHandle = 0;
        let rc = unsafe { xn_open(blobs.as_ptr(), blobs.len(), opts.as_ptr(), &mut handle) };
        (rc, handle)
    }

    /// The control for the two rejection tests below: the identical two-blob
    /// call with a perfectly ordinary extra-attachment name *succeeds*. Without
    /// this, "rejected" would be unfalsifiable — a two-attachment open that
    /// failed for some unrelated reason would make both tests pass for the
    /// wrong reason.
    #[test]
    fn c_abi_open_accepts_a_well_formed_extra_attachment() {
        let (rc, handle) = open_with_extra_attachment_named(b"extra-font");
        assert_eq!(
            rc, XN_OK,
            "a well-formed second attachment must be accepted"
        );
        assert_ne!(handle, 0);
        assert_eq!(xn_close(handle), XN_OK);
    }

    /// SPEC-07 §"Security": "C strings NUL-terminated with embedded-NUL
    /// rejection; attachment names length-delimited (no NUL scanning of
    /// untrusted memory)". The name is read by `name_len`, never scanned for a
    /// terminator, so an embedded NUL is a real byte in a real name — and is
    /// rejected rather than silently truncating the name to the prefix before
    /// it, which is exactly how a length/terminator mismatch becomes a
    /// smuggling primitive.
    #[test]
    fn c_abi_open_rejects_an_embedded_nul_in_an_attachment_name() {
        let (rc, handle) = open_with_extra_attachment_named(b"ex\0tra");
        assert_eq!(rc, XnCode::InvalidArg.as_i32());
        assert_eq!(handle, 0, "no handle may be issued on a rejected open");
    }

    /// Invalid UTF-8 in an attachment name is `E_INVALID_ARG`, not a panic
    /// and not a lossy conversion — the name is a `&str` on the Rust side and
    /// the grammar (API-REQ-28) says "names UTF-8". A lossy conversion would
    /// turn these three bytes into three replacement characters and open the
    /// package under a name the caller never asked for.
    #[test]
    fn c_abi_open_rejects_a_non_utf8_attachment_name() {
        let (rc, handle) = open_with_extra_attachment_named(&[0xFF, 0xFE, 0x80]);
        assert_eq!(rc, XnCode::InvalidArg.as_i32());
        assert_eq!(handle, 0, "no handle may be issued on a rejected open");
    }

    /// A real engine-level error (zero-length document blob, SPEC-07's own
    /// edge-case list) crosses the ABI as its real catalog code and leaks no
    /// slot: 64 consecutive failing opens must still leave the table empty
    /// enough for a real one to succeed.
    #[test]
    fn c_abi_open_reports_engine_errors_and_leaks_no_slot() {
        let name = CString::new("document").unwrap();
        let opts = CString::new("{}").unwrap();
        let empty: [u8; 0] = [];
        let blob = XnBlob {
            name: name.as_ptr(),
            name_len: name.as_bytes().len(),
            bytes: empty.as_ptr(),
            len: 0,
        };
        for _ in 0..registry::SLOT_COUNT {
            let mut handle: XnHandle = 7;
            let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
            assert_eq!(
                rc,
                XnCode::InvalidArg.as_i32(),
                "a zero-length document blob is E_INVALID_ARG"
            );
            assert_eq!(handle, 0);
        }
        let handle = open_fixture("minimal.pptx");
        assert_eq!(xn_close(handle), XN_OK);
    }

    /// App L C.7's layout assertions: "sizeof(XnBlob)==32, sizeof(XnBuf)==24
    /// on LP64, and the struct field offsets --- an accidental field reorder
    /// fails CI before it fails a user". Restricted to 64-bit targets because
    /// the spec states the numbers for LP64; the field *order* check below is
    /// width-independent.
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn c_abi_struct_layout_matches_the_header() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!(size_of::<XnBuf>(), 24);
        assert_eq!(size_of::<XnBlob>(), 32);
        assert_eq!(size_of::<XnHandle>(), 8);
        assert_eq!(align_of::<XnBuf>(), 8);

        assert_eq!(offset_of!(XnBuf, ptr), 0);
        assert_eq!(offset_of!(XnBuf, len), 8);
        assert_eq!(offset_of!(XnBuf, cap), 16);
        assert_eq!(offset_of!(XnBlob, name), 0);
        assert_eq!(offset_of!(XnBlob, name_len), 8);
        assert_eq!(offset_of!(XnBlob, bytes), 16);
        assert_eq!(offset_of!(XnBlob, len), 24);
    }

    /// The two API-REQ-28 ceilings this module restates so it can bound a
    /// length *before* forming a slice from it. This pins the numbers against
    /// the spec text and exercises the over-cap side of each; it deliberately
    /// does **not** claim to prove the two copies (here and in
    /// `xenon_core::engine`'s `validate_blobs`) agree — both reject with the
    /// same `E_INVALID_ARG`, and with no `xn_take_last_error` in this slice
    /// there is no observable at the C boundary that could tell the two
    /// rejections apart. Closing that gap needs either exported constants in
    /// `xenon-core` or the error-record drain; until then this is a
    /// spec-number pin plus a no-panic/over-cap check, and nothing more.
    #[test]
    fn abi_attachment_ceilings_pin_the_api_req_28_numbers() {
        assert_eq!(MAX_ATTACHMENTS, 64, "API-REQ-28: <=64 attachments");
        assert_eq!(
            MAX_ATTACHMENT_NAME_LEN, 256,
            "API-REQ-28: names <=256 bytes"
        );

        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let opts = CString::new("{}").unwrap();
        let mut handle: XnHandle = 0;

        // A 257-byte name: over this module's own pre-slice bound.
        let long_name = vec![b'a'; MAX_ATTACHMENT_NAME_LEN + 1];
        let blob = XnBlob {
            name: long_name.as_ptr().cast::<c_char>(),
            name_len: long_name.len(),
            bytes: bytes.as_ptr(),
            len: bytes.len(),
        };
        assert_eq!(
            unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) },
            XnCode::InvalidArg.as_i32()
        );
        assert_eq!(handle, 0);

        // 65 attachments: over the count ceiling, rejected before the
        // `XnBlob` array is ever turned into a slice.
        let name = CString::new("document").unwrap();
        let array = vec![blob_of(&name, &bytes); MAX_ATTACHMENTS + 1];
        assert_eq!(
            unsafe { xn_open(array.as_ptr(), array.len(), opts.as_ptr(), &raw mut handle,) },
            XnCode::InvalidArg.as_i32()
        );
        assert_eq!(handle, 0);
    }
}
