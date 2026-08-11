//! The `extern "C"` surface itself: App L C.7's POD structs and the first
//! four of its fourteen callable symbols.
//!
//! **Which four, and why these.** App L C.7 freezes fourteen symbols for
//! 0.1. This module implements [`xn_open`], [`xn_close`],
//! [`xn_model_view`], and (in [`crate::buf`]) `xn_free_buf` — a spine
//! rather than a sample. Together they exercise every mechanism the other
//! ten need and none of them can be written without: the App L C.3 slot
//! registry and its generation-checked handle validation
//! ([`crate::registry`]), the `XnBuf` allocate/hand-off/free ownership
//! cycle nine of the fourteen symbols share ([`crate::buf`]), the
//! precondition order C.3 fixes ("pointer null checks, handle validation,
//! UTF-8 validation of `const char*` arguments ..., zeroing of
//! out-buffers, *then* `catch_unwind`"), and ARCH-REQ-12 panic containment
//! ([`crate::guard::call_guarded`]). Adding `xn_verify` or `xn_render_png`
//! next is then a matter of one engine call each, not new boundary
//! machinery.
//!
//! **Which ten are NOT here** (an honest inventory, not an omission):
//! `xn_get_library_info`, `xn_take_last_error`, `xn_cancel`,
//! `xn_slide_count`, `xn_render_png`, `xn_verify`, `xn_compile_timeline`,
//! `xn_apply_transaction`, `xn_last_changeset`, `xn_serialize`, plus the
//! `xn_version` accessor C.7 counts separately. The most user-visible
//! consequence is `xn_take_last_error`'s absence: every function below
//! returns a catalog `int32_t` that says *which* error class occurred, but
//! the rich API-REQ-27 record behind it (`stage`, `message`, `details` —
//! already built by [`xenon_core::error::XnError`] and already carried
//! through [`crate::guard::call_guarded`]) is dropped on the floor at this
//! boundary because there is no thread-local error channel to park it in
//! yet. A C caller today learns `E_NOT_OPC`, not *why*.
//!
//! **No `cbindgen` header yet.** ARCH-REQ-16 requires the C header to be
//! generated with a checked-in golden diffed in CI; `cbindgen` is not an
//! approved dependency under ARCH-REQ-18 (it is absent from
//! `specs/dependencies-v0.1.toml`), and adding one is an intake-scored
//! change request, not a side effect of this slice. The struct definitions
//! below are written to match C.7's listing field-for-field and in order so
//! that a hand-written or generated header agrees with them, and the layout
//! assertions at the bottom of this file pin the sizes C.7 names — but
//! `include/xenon.h` does not exist and this slice does not create it.

use core::ffi::c_char;
use std::ffi::CStr;

use xenon_core::engine::Blob;
use xenon_core::error::XnCode;

use crate::buf;
use crate::guard::call_guarded;
use crate::registry::{self, XnHandle};

/// App L C.7's `XN_OK`. Spelled out rather than reached through
/// [`XnCode::Ok`] at each return site so the success path reads the way the
/// header does.
const XN_OK: i32 = 0;

/// API-REQ-28's attachment-count ceiling, re-stated here as a
/// *pre-dereference* guard: [`xn_open`] must decide whether `n_blobs` is
/// plausible before it forms a slice over caller memory, because forming
/// the slice is itself the dangerous act. `xenon_core::engine::Engine::
/// open` re-checks the same ceiling authoritatively (along with name
/// lengths, duplicates, and the total-bytes ceiling) — this constant is a
/// safety guard, not the validation, and the two agreeing is not something
/// this crate can enforce from here since the core's copy is private.
const MAX_ATTACHMENTS: usize = 64;

/// The same *pre-dereference* guard as [`MAX_ATTACHMENTS`], for a single
/// blob's own `name_len` field: [`xn_open`] must bound it before calling
/// `from_raw_parts` on it, because forming that slice unbounded is itself
/// the dangerous act, independent of whatever `xenon_core::engine::
/// Engine::open`'s own re-validation later decides about the name's
/// content. API-REQ-28's own 256-byte name ceiling does double duty here.
const MAX_ATTACHMENT_NAME_LEN: usize = 256;

/// App L C.7:
/// ```c
/// typedef struct XnBlob {
///     const char*    name;      /* UTF-8, API-REQ-28 grammar   */
///     size_t         name_len;
///     const uint8_t* bytes;     /* caller-owned; never retained */
///     size_t         len;
/// } XnBlob;
/// ```
/// Field order and types are the header's, verbatim. Note `name` carries an
/// explicit `name_len` and is therefore **not** required to be
/// NUL-terminated — unlike the `const char*` option/query arguments, which
/// are.
///
/// "caller-owned; never retained" is enforced by construction rather than
/// by discipline: [`xn_open`] turns these into `xenon_core::engine::Blob`
/// values that live only for the duration of the `Engine::open` call, and
/// `Engine` has no lifetime parameter, so the compiler itself rejects any
/// version of this code that tried to keep the caller's pointers alive
/// past the call.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XnBlob {
    pub name: *const c_char,
    pub name_len: usize,
    pub bytes: *const u8,
    pub len: usize,
}

/// App L C.7:
/// ```c
/// typedef struct XnBuf {   /* engine-owned output buffer */
///     uint8_t* ptr;        /* free exactly once          */
///     size_t   len;
///     size_t   cap;        /* opaque to callers          */
/// } XnBuf;
/// ```
/// See [`crate::buf`] for the ownership contract and
/// [`crate::buf::xn_free_buf`] for the release side.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XnBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

/// Read a NUL-terminated, UTF-8 `const char*` argument.
///
/// App L C.3's precondition list names this step explicitly ("UTF-8
/// validation of `const char*` arguments (NUL-terminated; embedded NUL =
/// `E_INVALID_ARG`)"). The embedded-NUL clause is unobservable from C —
/// a C string simply ends at its first NUL — but it is not vacuous: it
/// governs bindings that pass a length-carrying string type down to this
/// ABI (App F's `ctypes`/JNI-shaped callers), which must reject rather than
/// silently truncate. This function sees only the C shape, so it enforces
/// the part it can: NUL-terminated, valid UTF-8.
///
/// # Safety
/// `ptr` must be non-null, must point to a NUL-terminated byte string, and
/// that string (including its terminator) must remain valid and unmodified
/// for the returned `&str`'s lifetime.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
unsafe fn c_str_arg<'a>(ptr: *const c_char) -> Result<&'a str, i32> {
    // SAFETY: delegated to this function's own contract, which every call
    // site below discharges by null-checking `ptr` first and by the ABI
    // contract that the caller's string outlives the call.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map_err(|_| XnCode::InvalidArg.as_i32())
}

/// App L C.7:
/// ```c
/// int32_t xn_open(const XnBlob* blobs, size_t n_blobs,
///                 const char* opts_json, XnHandle* out);
/// ```
///
/// Opens a document (App L C.6.1) and returns a handle for it through
/// `out`. Returns `XN_OK` on success, or a frozen-catalog code
/// (`E_INVALID_ARG`, `E_NOT_OPC`, `E_ENCRYPTED`, `E_MALFORMED_REQUIRED`,
/// `E_RESOURCE`, `E_INTERNAL`) on failure.
///
/// **Overwrite semantics — read this before reusing an `XnHandle`
/// variable.** `*out` is set to `0` (the permanently-invalid handle)
/// *before* any work happens, and is written with a real handle only on the
/// success path. A caller that reuses one `XnHandle` variable across
/// several `xn_open` attempts therefore never sees a stale handle from an
/// earlier attempt after a failed one — the variable is cleared, not left
/// alone. This is App L C.3's "zeroing of out-buffers" precondition, and it
/// is the difference between a failed open being safe to `xn_close`
/// unconditionally (it returns `E_INVALID_HANDLE`, harmlessly) and it
/// closing somebody else's document.
///
/// **Precondition order** (App L C.3, in the order that section lists them,
/// which is also the order they are checked here): `out`'s own null check
/// comes first because a null `out` cannot be zeroed; then the zeroing;
/// then `blobs`/`n_blobs` plausibility *before* any slice is formed over
/// caller memory; then per-blob null checks and UTF-8 validation; then the
/// engine call inside `catch_unwind`.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out` is non-null, well-aligned, and points to writable storage for
///   one `XnHandle` (8 bytes). A null `out` is detected and reported as
///   `E_INVALID_ARG`; a misaligned or dangling non-null `out` cannot be
///   detected and is undefined behavior.
/// * `blobs` is either null (reported as `E_INVALID_ARG`) or points to
///   `n_blobs` consecutive, initialized, well-aligned `XnBlob` values.
/// * For each of those blobs, `bytes` points to `len` readable bytes and
///   `name` points to `name_len` readable bytes. A null `bytes` or `name`
///   is detected and reported as `E_INVALID_ARG` — importantly, a null
///   pointer is rejected *even when its length is 0*, because forming a
///   zero-length Rust slice from a null pointer is itself undefined
///   behavior.
/// * `opts_json` is either null (reported as `E_INVALID_ARG`) or a
///   NUL-terminated UTF-8 string.
/// * None of the above memory is mutated by another thread during the call.
///
/// The library does **not** retain any of the caller's pointers past this
/// call; see [`XnBlob`]'s doc comment for why that is a compiler-enforced
/// property rather than a promise.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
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
    // SAFETY: `out` is non-null by the check above and, by this function's
    // contract, points to writable, aligned storage for one `XnHandle`.
    unsafe { out.write(0) };

    if blobs.is_null() || n_blobs == 0 || n_blobs > MAX_ATTACHMENTS {
        return XnCode::InvalidArg.as_i32();
    }
    if opts_json.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `opts_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let opts = match unsafe { c_str_arg(opts_json) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    let mut owned: Vec<Blob<'_>> = Vec::with_capacity(n_blobs);
    for index in 0..n_blobs {
        // SAFETY: `blobs` is non-null and, by contract, points to at least
        // `n_blobs` initialized `XnBlob` values; `index < n_blobs`, so
        // `add(index)` stays inside that allocation.
        let blob = unsafe { *blobs.add(index) };
        if blob.name.is_null() || blob.bytes.is_null() {
            return XnCode::InvalidArg.as_i32();
        }
        // Same ordering rule as `n_blobs` above: bound each per-blob length
        // *before* forming a slice over it, rather than trusting the
        // caller's contract alone once inside the unsafe block.
        // `MAX_ATTACHMENT_NAME_LEN` does that job for `name_len`; `len` (the
        // byte payload) has no such grammar ceiling, so it gets the
        // `isize::MAX` bound `from_raw_parts` itself requires.
        if blob.name_len == 0 || blob.name_len > MAX_ATTACHMENT_NAME_LEN {
            return XnCode::InvalidArg.as_i32();
        }
        if blob.len > isize::MAX as usize {
            return XnCode::InvalidArg.as_i32();
        }
        // SAFETY: `name` is non-null and, by contract, points to
        // `name_len` readable bytes for the duration of this call;
        // `name_len` is bounded above.
        let name_bytes =
            unsafe { core::slice::from_raw_parts(blob.name.cast::<u8>(), blob.name_len) };
        let Ok(name) = core::str::from_utf8(name_bytes) else {
            return XnCode::InvalidArg.as_i32();
        };
        // SAFETY: `bytes` is non-null and, by contract, points to `len`
        // readable bytes for the duration of this call; `len` is bounded
        // above by `isize::MAX`.
        let bytes = unsafe { core::slice::from_raw_parts(blob.bytes, blob.len) };
        owned.push(Blob { name, bytes });
    }

    // `open_guarded`, not a second `call_guarded("open", ...)` written out
    // here: that helper predates this symbol and is the crate's stated
    // panic-contained open, so routing through it keeps one containment
    // path rather than two that can drift.
    let engine = match crate::open_guarded(&owned, opts) {
        Ok(engine) => engine,
        Err(err) => return err.code(),
    };
    let handle = match registry::allocate(engine) {
        Ok(handle) => handle,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above; `out` has not
    // been invalidated in between (nothing here can free caller memory).
    unsafe { out.write(handle) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_close(XnHandle h);           /* idempotent-safe teardown */
/// ```
///
/// Drops the engine `h` names and retires `h` along with every other copy
/// of it (App L C.6.8: "returns `XN_OK` on first close, `E_INVALID_HANDLE`
/// after — teardown code may call it unconditionally"). `E_BUSY` if an
/// operation is in flight on the same slot.
///
/// **This function is not an `unsafe fn`, and that is the point.** It is
/// the one symbol in this module that takes no pointer, so there is no
/// contract for a caller to violate: App L C.3's integer-handle design
/// ("the library never dereferences caller-supplied memory to validate
/// identity") means a garbage, stale, or invented `h` is a *defined*
/// `E_INVALID_HANDLE`, not undefined behavior. `unsafe` markers in this
/// module track real obligations; adding one here for symmetry would
/// dilute the ones that matter. It still carries an `#[allow(unsafe_code)]`
/// — rustc's `unsafe_code` lint fires on the `#[no_mangle]` attribute
/// itself ("declaration of a `no_mangle` function ... the linker's
/// behavior with multiple libraries exporting duplicate symbol names is
/// undefined"), which is a symbol-collision concern rather than a
/// memory-safety one, and is a good reason for the crate-local lint to be
/// `deny` rather than `allow`: it means every exported symbol has to be
/// declared here on purpose.
///
/// **Not implemented from C.6.8's contract**: the bounded wait for a busy
/// slot (App L C.1's 50 ms poll invariant). A `BUSY` slot returns `E_BUSY`
/// immediately instead of waiting, and there is no cancel-epoch bump
/// because [`crate::registry`] has no cancel epoch yet.
#[allow(unsafe_code)] // `#[no_mangle]` itself trips the lint; see the doc comment above.
#[no_mangle]
pub extern "C" fn xn_close(h: XnHandle) -> i32 {
    match registry::release(h) {
        Ok(()) => XN_OK,
        Err(code) => code,
    }
}

/// App L C.7:
/// ```c
/// int32_t xn_model_view(XnHandle h, const char* query_json, XnBuf* out_json);
/// ```
///
/// App L C.6.2's read surface: answers `query_json` and writes the response
/// JSON into an engine-owned buffer at `*out_json`, which the caller must
/// release with [`crate::buf::xn_free_buf`]. The engine behind this call
/// (`xenon_core::engine::Engine::model_view`) currently answers exactly one
/// of C.6.2's query kinds, `"meta"`; the other five return `E_QUERY`, as
/// does a kind outside the grammar entirely. That scope limit belongs to
/// `xenon-core`, not to this boundary — see `Engine::model_view`'s own doc
/// comment.
///
/// **Overwrite semantics.** `*out_json` is set to the all-zero buffer
/// before any work happens and is written with a real buffer only on the
/// success path. Two things follow, and both are load-bearing for a C
/// caller: a failed call never leaves a pointer from a *previous*
/// successful call sitting in a reused `XnBuf` variable (which the caller
/// would then free a second time), and `xn_free_buf` on the out-parameter
/// after a failure is a no-op by the header's own `{0}` rule, so cleanup
/// paths can be unconditional.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out_json` is non-null, well-aligned, and points to writable storage
///   for one [`XnBuf`] (24 bytes on a 64-bit target). Null is detected and
///   reported as `E_INVALID_ARG`; misaligned or dangling is undefined
///   behavior.
/// * `query_json` is either null (reported as `E_INVALID_ARG`) or a
///   NUL-terminated UTF-8 string that stays valid for the call.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_json` and must release it
/// exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_model_view(
    h: XnHandle,
    query_json: *const c_char,
    out_json: *mut XnBuf,
) -> i32 {
    if out_json.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    if query_json.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `query_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let query = match unsafe { c_str_arg(query_json) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    // The response is built while the slot is held BUSY and only handed to
    // the allocator afterwards, so no engine borrow escapes the closure.
    let mut response: Option<String> = None;
    let outcome = registry::with_engine(h, |engine| {
        match call_guarded("model_view", || engine.model_view(query)) {
            Ok(json) => {
                response = Some(json);
                Ok(())
            }
            Err(err) => Err(err.code()),
        }
    });
    if let Err(code) = outcome {
        return code;
    }
    let Some(json) = response else {
        // `with_engine` returned Ok without the closure setting `response`
        // is not reachable today; degrade to a catalog code rather than
        // reporting success with an empty buffer, which a caller would read
        // as a legitimately empty response.
        return XnCode::Internal.as_i32();
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(json.into_bytes())) };
    XN_OK
}

/// App L C.7's conformance-test layout assertions, in the strongest form
/// available: `const` assertions are checked at compile time, so a field
/// reorder or type change "fails CI before it fails a user" — C.7's own
/// stated goal — without needing the test binary to run at all.
///
/// C.7 pins `sizeof(XnBlob)==32` and `sizeof(XnBuf)==24` "on LP64". Those
/// exact numbers are asserted below only where they hold; the reference
/// Windows dev machine for this repo is `x86_64-pc-windows-gnu`, which is
/// LLP64, not LP64 — `long` is 32 bits there — but every field in both
/// structs is a pointer or a `size_t`, so both structs are
/// pointer-width-homogeneous and the numbers coincide on any 64-bit target.
/// The width-relative assertions hold everywhere and are what actually
/// catches a reorder-by-type-change.
const _: () = {
    assert!(core::mem::size_of::<XnBuf>() == 3 * core::mem::size_of::<usize>());
    assert!(core::mem::size_of::<XnBlob>() == 4 * core::mem::size_of::<usize>());
    assert!(core::mem::size_of::<XnHandle>() == 8);
};
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<XnBuf>() == 24);
    assert!(core::mem::size_of::<XnBlob>() == 32);
};
