//! App L C.3's `xn_get_library_info` — the pre-open version handshake, and
//! the one symbol in the fourteen a `dlopen`ing client can call before it
//! has a handle, a document, or any reason to trust the library it just
//! loaded.
//!
//! **C.3 and C.7 do not agree on this symbol, and this module follows
//! C.3.** App L C.3's normative signature listing (`appendix/
//! appL-body.tex:150`) opens with `int32_t xn_get_library_info(XnBuf*
//! out);   /* pre-open version handshake: API/engine/schema versions */`
//! and counts it among the frozen fourteen; C.7's full header listing
//! (`:268-271`) instead carries `const char* xn_version(void)` plus an
//! `xn_capabilities(XnHandle, XnBuf*)` that C.3 does not list. That is a
//! real discrepancy in the spec, not a reading error, and this slice does
//! not try to resolve it by picking a winner: it implements C.3's
//! `xn_get_library_info` here and C.7's `xn_version` in [`crate::lasterr`]
//! (both are cheap, neither contradicts the other, and they answer
//! genuinely different questions — see `xn_version`'s own doc comment).
//! `xn_capabilities` is NOT implemented; C.13's "branch on `capabilities`
//! not on version strings" advice therefore has no symbol behind it yet,
//! which is worth knowing before building a client around that advice.
//!
//! **What this payload deliberately does NOT contain.** SPEC-07's field
//! reference for the version payload (`specs/spec07.tex:138`) names a
//! complete v0.1 field set: `engine`, `api`, `schemas`, `fontset_fp`,
//! `features`, `coverage_version`, `tolerances_default`, `open_handles`,
//! and `build`. Four of those can be sourced truthfully from this
//! workspace today and are emitted below. The other five are omitted
//! rather than filled with plausible-looking values:
//!
//! * `schemas` — C.15 indexes thirteen `*.schema.json` files; none of them
//!   exist in this repository (`git ls-files '*.schema.json'` is empty on
//!   this branch's base commit), so any map emitted here would be a
//!   promise about artifacts that do not exist. Two version strings *are*
//!   real in-tree (`error.rs`'s private `ERROR_SCHEMA_VERSION` and the
//!   `"modelview_version":"0.1"` in `Engine::model_view`'s `"meta"`
//!   response), but both are `xenon-core`-private literals this crate
//!   would have to re-spell — a second source of truth for a version
//!   number is precisely the drift C.13 exists to prevent.
//! * `fontset_fp` — a fingerprint of the *bundled* font set; no such
//!   fingerprint is computed anywhere in the workspace.
//! * `features` (`simd`, `threads`, `testhooks`) — there are no such build
//!   flags to report.
//! * `coverage_version` / `tolerances_default` — no in-tree source.
//! * `build` (commit hash + profile) — reading a commit hash into the
//!   binary needs a `build.rs` emitting it at compile time; this slice
//!   adds no build script.
//!
//! Additive evolution (C.13: "api minor bump => additive only") is what
//! makes omission the right call rather than a stub: a later run adding
//! `schemas` to this object is an additive change a conforming consumer
//! must already tolerate, whereas shipping `"fontset_fp":"unknown"` today
//! would put a value into the contract that a consumer could branch on.

use xenon_core::error::XnCode;

use crate::abi::XnBuf;
use crate::buf;
use crate::registry;

/// App L C.7's `#define XN_API_MAJOR 0`. Exposed as a Rust constant as
/// well as being baked into the payload below so the two can be compared
/// by a test rather than being two independent literals.
pub const XN_API_MAJOR: u32 = 0;

/// App L C.7's `#define XN_API_MINOR 1`.
pub const XN_API_MINOR: u32 = 1;

/// The version of *this payload's own shape*, bumped alongside any change
/// to the field set or field order below — the same role
/// `error_version` plays for the API-REQ-27 error record and
/// `modelview_version` plays for a ModelView response. Without it, a
/// consumer that has to tolerate C.13's additive evolution has no way to
/// tell "field absent because this build is older" from "field absent
/// because it was never emitted".
const INFO_VERSION: &str = "0.1";

/// App L C.3:
/// ```c
/// int32_t xn_get_library_info(XnBuf* out);   /* pre-open version handshake:
///                                               API/engine/schema versions */
/// ```
///
/// Writes the handshake JSON into an engine-owned buffer at `*out`, which
/// the caller releases with [`crate::buf::xn_free_buf`]. Takes no handle:
/// this is the call a dynamically-loaded client makes *before* `xn_open`,
/// to decide whether it can talk to this library at all.
///
/// **The exact payload**, field order fixed (a golden-comparable string,
/// like every other JSON this workspace emits):
///
/// ```json
/// {"info_version":"0.1","api":{"major":0,"minor":1},"engine":"0.1.0","open_handles":0}
/// ```
///
/// * `info_version` — this object's shape version; see [`INFO_VERSION`].
/// * `api` — C.7's `XN_API_MAJOR`/`XN_API_MINOR`. C.13's compatibility
///   promise is stated in terms of exactly this pair: "same api
///   major.minor => every documented call and schema shape holds".
/// * `engine` — the engine semver (`env!("CARGO_PKG_VERSION")`, i.e. the
///   workspace version), the same string [`crate::lasterr::xn_version`]
///   returns. C.13 names parsing this to predict behavior ("`>=0.1.3` has
///   the fix") as *the* anti-pattern; it is here for support and logging.
/// * `open_handles` — how many slots currently hold a live engine
///   (`crates/xenon-ffi/src/registry.rs`'s `open_handle_count`).
///   SPEC-07's field reference calls this "the one mutable field, the
///   handle-leak observable" (`specs/spec07.tex:138`) — a client that
///   opens and closes in a loop can watch it stay flat.
///
/// Five further fields SPEC-07 names are deliberately absent; this
/// module's own doc comment lists each one and why.
///
/// **Return codes.** `XN_OK`, or `E_INVALID_ARG` for a null `out`. There
/// is no failure mode in between: the payload is built from constants and
/// one atomic read, and it allocates exactly once.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out` is non-null, well-aligned, and points to writable storage for
///   one [`XnBuf`] (24 bytes on a 64-bit target). Null is detected and
///   reported as `E_INVALID_ARG`; misaligned or dangling is undefined
///   behavior.
///
/// On success the caller takes ownership of `*out` and must release it
/// exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_get_library_info(out: *mut XnBuf) -> i32 {
    if out.is_null() {
        // Not parked into the thread channel: this symbol is the one a
        // client calls *before* it has established anything, and quietly
        // clobbering whatever record was already waiting there would be a
        // surprising side effect of a pure query.
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: `out` is non-null by the check above and, by this function's
    // contract, points to writable, aligned `XnBuf` storage. App L C.3's
    // precondition order: zero the out-buffer before any work.
    unsafe { out.write(buf::empty()) };

    let json = library_info_json();
    // SAFETY: same justification as the zeroing write above.
    unsafe { out.write(buf::alloc(json.into_bytes())) };
    XnCode::Ok.as_i32()
}

/// The payload [`xn_get_library_info`] hands back, as a Rust `String`.
///
/// Split out from the `extern "C"` symbol so that the JSON can be asserted
/// byte-for-byte by a test without going through a raw pointer — and,
/// more importantly, so the one place the field order lives is a place a
/// test can read. No escaping is applied because no field is
/// caller-influenced: every string in it is either a fixed literal or
/// `CARGO_PKG_VERSION`, which Cargo constrains to semver characters.
pub(crate) fn library_info_json() -> String {
    format!(
        "{{\"info_version\":\"{INFO_VERSION}\",\"api\":{{\"major\":{XN_API_MAJOR},\
         \"minor\":{XN_API_MINOR}}},\"engine\":\"{}\",\"open_handles\":{}}}",
        env!("CARGO_PKG_VERSION"),
        registry::open_handle_count(),
    )
}
