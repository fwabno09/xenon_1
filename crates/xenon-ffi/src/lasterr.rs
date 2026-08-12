//! App L C.6.8's `xn_take_last_error` channel — the thing that finally
//! *reads* the API-REQ-27 record `xenon_core::error::XnError` has been
//! building all along.
//!
//! **Why this module exists at all.** `XnError` builds a six-field JSON
//! record (`error_version`, `code`, `name`, `stage`, `message`, `details`)
//! at construction time, and until this run nothing outside `xenon-core`
//! read it. That is not an inference — `crates/xenon-core/src/error.rs`
//! says so in its own doc comment ("Who actually reads this record today:
//! nothing outside `xenon-core` ... `xenon-ffi` builds and forwards
//! `XnError` ... but never reads its record"), and a grep for `.record()`
//! across `crates/` on this branch's base commit returned only assertions
//! inside `xenon-core`'s own tests (`engine.rs:1455`, `model_view.rs:528`,
//! `open_options.rs:523`, `render_opts.rs:358`,
//! `tests/compile_timeline_e2e.rs:242`) plus the definition itself. Every
//! symbol in [`crate::abi`] returned a bare catalog `int32_t` and dropped
//! the record on the floor: a C caller learned `E_NOT_OPC`, never *why*.
//! [`xn_take_last_error`] is the consumer that changes that, and this
//! module is the parking lot the record waits in between the failing call
//! and the caller asking for it.
//!
//! **Where a record is parked, and why it is never one shared global.**
//! App L C.3 lists exactly one sanctioned exception to SPEC-02
//! ARCH-REQ-3's no-global-mutable-state rule, and its scope is "FFI handle
//! validation only" — the slot table. A single process-wide `static
//! LAST_ERROR` would be a *second* global, and a badly behaved one: two
//! handles (or two threads) failing in either order would overwrite each
//! other's record, so a caller draining after its own failed call could
//! read somebody else's `stage`/`message` and act on it. That is a
//! diagnostic that lies, which is worse than no diagnostic. So there are
//! two storages and no global:
//!
//! * **Per-handle.** An error produced by an operation that reached the
//!   engine through a *live* handle is parked in that handle's own slot
//!   ([`crate::registry::park_error`]); the storage is a `Mutex<Option<
//!   String>>` field on the `Slot`, so handle A and handle B cannot touch
//!   each other's record at all — they are different allocations, not one
//!   guarded by a lock. `xn_take_last_error(h, ...)` drains that one.
//! * **Thread-local.** Everything else parks in [`take_handleless`]'s
//!   channel: `xn_open`'s failures (no handle exists yet — this is the
//!   case that forced the design), and any precondition failure that never
//!   reached a live slot (null pointer, non-UTF-8 `const char*`, a stale
//!   handle, `E_BUSY`). App L C.6.8 names this channel explicitly: "with
//!   handle 0 drains the thread-local channel". Thread-local, not global,
//!   for the same reason as above — two threads each calling `xn_open` on
//!   their own bad file must each read back their own failure.
//!
//! The rule in one sentence, which is also what the doc comments on the
//! symbols promise: **an error attributable to a live handle parks in that
//! handle; every other error parks in the calling thread's channel.**
//!
//! **"Take" is not a spelling accident.** C.6.8 says "drains". The record
//! is *moved out* on read, so a second [`xn_take_last_error`] with no
//! intervening failure reports the empty record (`XN_OK`, `len == 0`)
//! rather than replaying the previous one. Without that, a caller polling
//! after a *successful* call would read a stale failure and report it —
//! the same lie the shared-global design would tell, just delayed.

use core::ffi::c_char;
use std::cell::RefCell;

use xenon_core::error::{XnCode, XnError};

use crate::abi::XnBuf;
use crate::buf;
use crate::registry::{self, XnHandle};

thread_local! {
    /// The handle-less channel (App L C.6.8's "thread-local channel").
    /// `RefCell`, not a lock: a thread-local is only ever touched by its
    /// own thread, and every borrow below is a short, non-reentrant
    /// take/replace with no user code running inside it.
    static HANDLELESS: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Park `err`'s API-REQ-27 record in the calling thread's channel,
/// replacing whatever was there.
///
/// Replacing rather than queueing is deliberate and matches the symbol's
/// name: the contract is *last* error, not an error log. A caller that
/// makes two failing calls and then drains once is asking about the most
/// recent one; keeping the older record would answer a question nobody
/// asked and would grow without bound in a long-lived process.
pub(crate) fn park_handleless(err: &XnError) {
    let record = err.record().to_string();
    HANDLELESS.with(|cell| {
        *cell.borrow_mut() = Some(record);
    });
}

/// Drain the calling thread's channel (see [`park_handleless`]).
fn take_handleless() -> Option<String> {
    HANDLELESS.with(|cell| cell.borrow_mut().take())
}

/// Build an `E_INVALID_ARG` for a boundary precondition that failed before
/// any handle was resolved, park it in the thread channel, and return the
/// catalog code the symbol must return.
///
/// This exists so that the `return XnCode::InvalidArg.as_i32()` lines in
/// [`crate::abi`] stop being dead ends. Before this run a C caller that
/// passed a null pointer got `1` and nothing else; now it gets `1` *and* a
/// record naming which argument of which stage was null. The `stage`
/// string is the same caller-supplied context
/// [`xenon_core::error::XnError::stage`] carries everywhere else (e.g.
/// `"open"`), so App D's cross-boundary walkthrough reads the same whether
/// the failure came from the engine or from the boundary in front of it.
pub(crate) fn invalid_arg(stage: &str, message: &str) -> i32 {
    let err = XnError::new(XnCode::InvalidArg, stage, message);
    park_handleless(&err);
    err.code()
}

/// Park a catalog code that this boundary produced *about* a handle
/// (`E_INVALID_HANDLE`, `E_BUSY`) in the thread channel, and return it.
///
/// These cannot be parked per-handle by construction: `E_INVALID_HANDLE`
/// means there is no slot to park in, and `E_BUSY` means another thread
/// owns the slot and its own record is the one that belongs there. The
/// thread channel is the only correct home for both, which is a second,
/// independent reason C.6.8's handle-0 channel has to exist.
pub(crate) fn park_boundary_code(code: XnCode, stage: &str, message: &str) -> i32 {
    let err = XnError::new(code, stage, message);
    park_handleless(&err);
    err.code()
}

/// App L C.3 / C.7:
/// ```c
/// int32_t xn_take_last_error(XnHandle h_or_0, XnBuf* out_json);
/// ```
///
/// Drains the last error record for `h_or_0` into an engine-owned buffer
/// at `*out_json`, which the caller releases with
/// [`crate::buf::xn_free_buf`]. App L C.6.8's sheet in full: "drains;
/// empty record (len 0) if none; with handle 0 drains the thread-local
/// channel."
///
/// **Return codes.** `XN_OK` whether or not a record was waiting — absence
/// is reported as the zeroed buffer (`ptr == NULL`, `len == 0`), not as an
/// error, because "you had no error" is not itself a failure. The only
/// non-`XN_OK` returns are `E_INVALID_ARG` (null `out_json`) and
/// `E_INVALID_HANDLE` (a non-zero `h_or_0` that does not name a live
/// slot). Note the asymmetry that follows and is intended: after a call
/// fails with `E_INVALID_HANDLE`, asking *that same dead handle* for the
/// record fails the same way — the record for it is in the thread channel,
/// and `xn_take_last_error(0, ...)` is how you read it.
///
/// **Which channel.** `h_or_0 == 0` reads the calling thread's channel;
/// any other value resolves to a slot and reads that slot's. `0` is the
/// permanently-invalid handle ([`crate::registry`]'s generation-parity
/// invariant guarantees it can never name a live engine), which is exactly
/// what makes it safe to spend as a sentinel here.
///
/// **This symbol does not take the slot `BUSY`.** App L C.3: "Every call
/// other than `xn_cancel`, `xn_take_last_error`, and `xn_close` makes the
/// `IDLE` to `BUSY` transition or returns `E_BUSY`." It is therefore
/// callable while another thread is mid-operation on the same handle, and
/// the per-slot error storage is a *separate* mutex from the one guarding
/// the `Engine` so that this cannot block behind a long render. The one
/// consequence worth stating: a record parked by an operation that is
/// still running is not yet visible, because the operation parks it on the
/// way out.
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
/// * `h_or_0` needs no guarantees at all — it is an integer, and every
///   value of it is defined (see [`crate::abi::xn_close`] on why).
///
/// On success with a non-empty record the caller takes ownership of
/// `*out_json` and must release it exactly once with
/// [`crate::buf::xn_free_buf`]; the empty case is the header's `{0}`
/// no-op buffer, so cleanup paths stay unconditional.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_take_last_error(h_or_0: XnHandle, out_json: *mut XnBuf) -> i32 {
    if out_json.is_null() {
        // Deliberately NOT parked: parking a record about a null
        // out-parameter into the very channel the caller just failed to
        // read would overwrite the record they were trying to fetch.
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    // App L C.3's precondition order: zero the out-buffer before any work.
    unsafe { out_json.write(buf::empty()) };

    let record = if h_or_0 == 0 {
        take_handleless()
    } else {
        match registry::take_error(h_or_0) {
            Ok(record) => record,
            Err(code) => return code,
        }
    };
    let Some(record) = record else {
        // C.6.8's "empty record (len 0) if none" — the buffer is already
        // zeroed above, so this is a successful "nothing to report".
        return XnCode::Ok.as_i32();
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(record.into_bytes())) };
    XnCode::Ok.as_i32()
}

/// App L C.7:
/// ```c
/// const char* xn_version(void);           /* "0.1.0" engine semver */
/// ```
///
/// The engine semver as a static, NUL-terminated C string. The pointer is
/// valid for the lifetime of the loaded library and must **not** be freed:
/// it addresses a `&'static str` in the library's own read-only data, not
/// an [`XnBuf`], which is why this is the one symbol in C.7's listing that
/// does not return `int32_t`.
///
/// The string is `env!("CARGO_PKG_VERSION")` — the workspace version in
/// the root `Cargo.toml` (`0.1.0` at the time of writing), taken from the
/// build rather than spelled out here so it cannot drift from the crate it
/// describes.
///
/// **Why it is separate from [`crate::info::xn_get_library_info`].** App L
/// C.3 lists `xn_get_library_info` in its fourteen and C.7's header
/// listing lists `xn_version`; they are not redundant. `xn_version` needs
/// no buffer and no free, so a `dlopen`ing client can call it before it
/// has agreed with the library about anything at all — including whether
/// its `XnBuf` layout matches. `xn_get_library_info` is the richer
/// handshake that C.13 actually wants callers to branch on.
///
/// This symbol is safe: it takes no arguments, so there is no contract for
/// a caller to violate.
#[allow(unsafe_code)] // `#[no_mangle]` itself trips the lint; no memory-safety obligation here.
#[no_mangle]
pub extern "C" fn xn_version() -> *const c_char {
    // `concat!` appends the NUL at compile time; the result is a
    // `&'static str` whose bytes are already exactly a C string, so no
    // allocation and no `CString` is involved and nothing can fail.
    concat!(env!("CARGO_PKG_VERSION"), "\0")
        .as_ptr()
        .cast::<c_char>()
}
