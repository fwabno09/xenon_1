//! The `extern "C"` surface itself: App L C.7's POD structs and thirteen of
//! its fourteen callable symbols, plus the `xn_version` accessor C.7 counts
//! separately, plus `xn_get_library_info` (C.3's name for a lifecycle slot
//! C.7 itself calls `xn_capabilities` — see the discrepancy note below).
//!
//! **Which thirteen, and why these.** App L C.7 freezes fourteen symbols
//! for 0.1. This module implements [`xn_open`], [`xn_close`], [`xn_cancel`],
//! [`xn_model_view`], [`xn_slide_count`], [`xn_render_png`], [`xn_verify`],
//! [`xn_take_last_error`], [`xn_compile_timeline`], [`xn_apply_transaction`],
//! [`xn_last_changeset`], [`xn_serialize`], and (in [`crate::buf`])
//! `xn_free_buf`.
//!
//! The first four ([`xn_open`], [`xn_close`], [`xn_model_view`],
//! [`xn_slide_count`]) were a spine rather than a sample: between them they
//! exercise every mechanism the rest need and none of them can be written
//! without — the App L C.3 slot registry and its generation-checked handle
//! validation ([`crate::registry`]), the `XnBuf` allocate/hand-off/free
//! ownership cycle most of the fourteen share ([`crate::buf`]), the
//! precondition order C.3 fixes ("pointer null checks, handle validation,
//! UTF-8 validation of `const char*` arguments ..., zeroing of out-buffers,
//! *then* `catch_unwind`"), and ARCH-REQ-12 panic containment
//! ([`crate::guard::call_guarded`]). [`xn_render_png`] and [`xn_verify`]
//! followed as one `xenon_core::engine::Engine` call each behind that same
//! machinery, [`xn_slide_count`]'s scalar out-parameter (`uint32_t*`, not
//! an `XnBuf*`) being the one genuinely new shape among those first seven.
//!
//! **[`xn_take_last_error`] is the payoff of that ordering in a different
//! sense than the render/verify trio was**: it is the first symbol in this
//! module that does NOT call into `xenon_core::engine::Engine` at all. It
//! reads back what every other symbol was already discarding — see
//! [`xn_take_last_error`]'s own doc comment for the storage design
//! (per-handle plus a thread-local handle-less channel, chosen specifically
//! so two live handles cannot clobber each other's record) and for the
//! honest boundary of what is and is not populated yet. [`xn_version`] and
//! [`xn_get_library_info`] round out that run: the former is C.7's own
//! "symbol 15", a bare non-catalog-return accessor outside the fourteen
//! entirely; the latter is discussed in its own paragraph below.
//!
//! **[`xn_cancel`] lands now that `crates/xenon-core/src/cancel.rs` is
//! real** (`git ls-tree master -- crates/xenon-core/src/cancel.rs` —
//! checked directly this run — used to come back empty;
//! `xenon_core::cancel::CancelHandle`/`CancelToken` and
//! `xenon_core::engine::Engine::cancel_handle` now exist). It wires
//! straight to the real thing rather than inventing a second, FFI-local
//! counter: [`crate::registry::allocate`] clones the just-opened engine's
//! own [`xenon_core::cancel::CancelHandle`] into a new per-slot cell before
//! the engine itself is moved into the slot, so bumping that cell through
//! [`crate::registry::cancel`] increments the EXACT epoch
//! `Engine::cancel_handle()` would hand any in-process Rust caller — see
//! [`xn_cancel`]'s own doc comment for why that cell has to live outside
//! [`crate::registry`]'s engine mutex rather than reached through it.
//! **What this bought at the time, and what a later run added.** Landing
//! `xn_cancel` alone did not yet make `E_CANCELLED` (App L C.6.3/C.6.4/
//! C.6.7 all list it) reachable from [`xn_render_png`], [`xn_verify`], or
//! [`xn_serialize`], because none of `Engine::render_png`/`Engine::verify`/
//! `Engine::serialize` had a poll point of their own. That gap is now
//! partly closed, in `xenon-core`, not in this crate: `Engine::verify` and
//! `Engine::serialize` each snapshot a token from `Engine::cancel_handle()`
//! at entry and poll it — `verify` once per slide, `serialize` once per
//! still-clean member (see `xenon_core::cancel`'s own module doc comment
//! for the current, complete list) — so [`xn_verify`] and [`xn_serialize`]
//! now genuinely can return `E_CANCELLED` through this boundary: a
//! `xn_cancel` call against a handle racing either symbol on another
//! thread bumps the exact epoch that call's freshly-snapshotted token
//! compares against, `call_guarded`/`with_engine` carry the resulting
//! `XnError` back as this catalog's `i32` unchanged, and
//! `xn_take_last_error` recovers its full record afterward like any other
//! failure. [`xn_render_png`] is unchanged: `Engine::render_png` still has
//! no poll point of its own, so a `xn_cancel` call against a handle
//! mid-`xn_render_png` still bumps the real epoch (observable from Rust via
//! a second `Engine::cancel_handle()` clone) but is not observed by that
//! in-flight render, which runs to completion regardless.
//!
//! **This run's other four** — [`xn_compile_timeline`],
//! [`xn_apply_transaction`], [`xn_last_changeset`], [`xn_serialize`] — are
//! again one `Engine` call each behind the identical machinery, plus two
//! new shapes of their own: [`xn_serialize`]'s two-`XnBuf*` out-parameter
//! pair (App L C.6.7: "Outputs. (pptx bytes, loss-summary JSON) --- both or
//! neither"), handled by [`engine_two_outputs`] rather than a third copy of
//! [`engine_bytes`]'s choreography; and [`xn_last_changeset`]'s JSON body,
//! which is deliberately *not* `xenon_core::engine::Engine::last_changeset`
//! (that method returns `&ChangeSet`, a typed Rust value with no C
//! representation) but the new `Engine::last_changeset_json` projection —
//! see that method's own doc comment, and [`xn_last_changeset`]'s, for the
//! honest accounting of which fields of App. E's full `changeset` envelope
//! this can and cannot populate. [`xn_apply_transaction`]'s own doc comment
//! names the sharpest instance of the error-detail gap [`xn_take_last_error`]
//! above exists to close: `E_MUTATION_REJECTED`'s per-op reasons (App L
//! C.6.6: "the same shape returns *in the error record's details*") are
//! real and built one crate down, and are now reachable from this boundary
//! precisely because [`xn_take_last_error`] landed this run too.
//!
//! **Which one of the fourteen is still NOT here** (an honest inventory,
//! not an omission), naming C.7's own header listing: `xn_capabilities`.
//! It needs no consequence paragraph the way `xn_cancel` used to: it is a
//! straightforward "not written yet", with no partial wiring anywhere else
//! in this crate that a caller could mistake for support.
//!
//! **A discrepancy inside Appendix L itself, now resolved one way on
//! purpose rather than left tied.** L C.2/C.3's symbol listing
//! (`appendix/appL-body.tex` line 150) names `xn_get_library_info` where
//! C.7's full header listing (line 315) names `xn_capabilities` for what is
//! recognizably the same "pre-open version handshake" lifecycle slot;
//! neither listing contains both, and both listings claim fourteen
//! callable symbols. A previous revision of this comment resolved the tie
//! in C.7's favor on the grounds that neither name was implemented, so
//! nothing depended on the choice. This run implements
//! [`xn_get_library_info`] under C.3's name — a real choice now, not a
//! deferred one, made because that is the name this run's own task
//! direction specified. A future slice implementing `xn_capabilities`
//! would be adding a fifteenth/sixteenth symbol alongside this one, not
//! filling the same gap, unless and until the spec text itself is
//! reconciled (a spec-text edit, out of this slice's scope, not a code
//! change this crate can make unilaterally).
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

use xenon_core::engine::{Blob, Engine};
use xenon_core::error::{XnCode, XnError};

use crate::buf;
use crate::guard::{call_guarded_tagged, Guarded};
use crate::registry::{self, BodyOutcome, XnHandle};

/// App L C.7's `XN_OK`. Spelled out rather than reached through
/// [`XnCode::Ok`] at each return site so the success path reads the way the
/// header does.
const XN_OK: i32 = 0;

/// App L C.7's `#define XN_API_MAJOR 0`. Restated as a Rust constant rather
/// than re-derived from anywhere, because nothing in this workspace defines
/// it as a named value yet (there is no generated `include/xenon.h` — see
/// this module's own doc comment). [`xn_get_library_info`] is this
/// constant's one reader.
const XN_API_MAJOR: u32 = 0;

/// App L C.7's `#define XN_API_MINOR 1`. See [`XN_API_MAJOR`]'s own doc
/// comment; the same reasoning applies verbatim.
const XN_API_MINOR: u32 = 1;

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

/// App L C.7:
/// ```c
/// const char* xn_version(void);           /* "0.1.0" engine semver */
/// ```
///
/// The one C.7 symbol with no `int32_t`/`XnHandle`/out-parameter shape at
/// all — C.7's own comment calls it "symbol 15 in the export list"
/// precisely because it sits outside the fourteen-symbol catalog-return
/// convention every other function in this module follows. It cannot fail
/// (there is no `XnCode` to report) and never touches caller memory, so
/// none of C.3's precondition machinery (null checks, handle validation,
/// zeroing, `catch_unwind`) applies — there is nothing here for a panic to
/// unwind out of, and no argument to validate.
///
/// **What "engine semver" means here, stated honestly.** App L C.2
/// sketches a distinct Rust surface, `pub fn version() -> &'static str;
/// // "xenon-core X.Y.Z"` (crate name plus version, on `xenon_core`
/// itself); C.7's own C comment on this exact symbol instead shows a bare
/// number, `"0.1.0"`. No such free function exists on `xenon_core` today —
/// `grep -n "pub fn version" crates/xenon-core/src/*.rs` returns nothing,
/// checked this run — so this returns this *crate's* own compiled
/// `CARGO_PKG_VERSION`, not a value read through any `xenon-core` API. That
/// number happens to equal what a hypothetical `xenon_core::engine::
/// version()` would report only because the workspace pins every member
/// crate's version together (`Cargo.toml`'s `[workspace.package] version =
/// "0.1.0"`, inherited by both crates via `version.workspace = true`). If
/// `xenon-core` and `xenon-ffi` are ever versioned independently, this
/// stops being true, and this function needs a real source of truth in
/// `xenon-core` that does not exist yet — that gap is recorded here, not
/// papered over.
///
/// # Safety
/// The returned pointer is `'static` (backed by a `concat!` literal in this
/// library's read-only data, never freed) and NUL-terminated per C.3's
/// `const char*` contract. The caller must not write through it and must
/// not pass it to [`crate::buf::xn_free_buf`] — that symbol only accepts an
/// `XnBuf` by value, so there is no type-level way to hand it this pointer
/// at all.
#[allow(unsafe_code)] // `#[no_mangle]` itself trips the lint; see `xn_close`'s own comment.
#[no_mangle]
pub extern "C" fn xn_version() -> *const c_char {
    /// `CARGO_PKG_VERSION` with an explicit NUL terminator baked in at
    /// compile time. `env!` alone produces a Rust `&str`, which is
    /// length-delimited and NOT NUL-terminated — C.3's `const char*`
    /// contract (NUL-terminated) needs the terminator to actually be part
    /// of the bytes this function hands out, not merely implied by the
    /// caller trusting a length it never received.
    const XN_VERSION_CSTR: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
    XN_VERSION_CSTR.as_ptr().cast::<c_char>()
}

/// App L C.3 (the lifecycle listing's `xn_get_library_info(XnBuf* out)`) /
/// C.13 (`version()`'s cross-binding contract: "engine semver, api
/// major.minor, per-schema versions"): the pre-open version handshake for
/// a dynamically loaded client that has not, and may never, call
/// [`xn_open`]. Takes no [`XnHandle`] at all, by design — App L C.3's own
/// parenthetical: "`xn_get_library_info` as the pre-open handshake for
/// dynamically loaded clients". See [`crate::abi`]'s own module doc comment
/// for why this run implements C.3's name for this slot rather than C.7's
/// competing `xn_capabilities`.
///
/// **The JSON payload, and what it does and does not claim.**
/// `{"api_major":<u32>,"api_minor":<u32>,"engine_version":"<string>",
/// "schema_versions":{...}}`. `api_major`/`api_minor` are C.7's own frozen
/// [`XN_API_MAJOR`]/[`XN_API_MINOR`]. `engine_version` is [`xn_version`]'s
/// own string, restated rather than called through a second code path, so
/// the two symbols cannot disagree about the version number. `
/// schema_versions` deliberately does NOT enumerate App L C.15's full
/// thirteen-file table: zero `*.schema.json` files exist anywhere in this
/// repository today (`find . -iname "*.schema.json"` — checked this run,
/// empty), so naming a version for a schema file this workspace has not
/// produced would be inventing information. The two entries it DOES carry
/// — `"error":"0.1"`, `"modelview":"0.1"` — are not invented: they are the
/// literal `"0.1"` tags [`xenon_core::error::XnError::record`]'s
/// `error_version` field and `Engine::model_view`'s `"meta"` response's
/// `modelview_version` field already emit, both already pinned by tests in
/// `xenon-core` (`crates/xenon-core/src/error.rs`'s
/// `record_has_the_exact_api_req_27_field_order_and_shape`; `crates/
/// xenon-core/src/engine.rs`'s own `"meta"` query tests, e.g.
/// `model_view_meta_reports_exact_json_for_three_slide_fixture`). This
/// function reports two real, independently-tested version strings, not
/// eleven fabricated ones; closing the remaining gap needs those eleven
/// schema files (and producers that version them) to exist first.
///
/// # Safety
///
/// * `out` is non-null, well-aligned, and points to writable storage for
///   one [`XnBuf`]. Null is detected and reported as `E_INVALID_ARG`;
///   misaligned or dangling is undefined behavior.
///
/// On success the caller takes ownership of `*out` and must release it
/// exactly once with [`crate::buf::xn_free_buf`], the same as every other
/// `XnBuf`-producing symbol in this module.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_get_library_info(out: *mut XnBuf) -> i32 {
    if out.is_null() {
        return reject(
            0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_get_library_info: out is NULL".to_string(),
        );
    }
    // SAFETY: `out` is non-null by the check above and, by this function's
    // contract, points to writable, aligned `XnBuf` storage.
    unsafe { out.write(buf::empty()) };

    let engine_version = env!("CARGO_PKG_VERSION");
    let json = format!(
        "{{\"api_major\":{XN_API_MAJOR},\"api_minor\":{XN_API_MINOR},\
         \"engine_version\":\"{engine_version}\",\
         \"schema_versions\":{{\"error\":\"0.1\",\"modelview\":\"0.1\"}}}}"
    );
    // SAFETY: same justification as the zeroing write above.
    unsafe { out.write(buf::alloc(json.into_bytes())) };
    XN_OK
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

/// The one exit path every raw precondition rejection in this module takes:
/// build the API-REQ-27 record the bare catalog `i32` alone cannot carry
/// (spec07 API-REQ-27: "A status code alone is not actionable: every
/// failure also records a structured error"), route it to the channel
/// `xn_take_last_error` will drain it from, and hand back the `i32` the C
/// ABI returns.
///
/// Until this function existed, every such rejection (null out-pointer,
/// null blobs, non-UTF-8 `const char*`, `xn_open`'s blob grammar, plus the
/// `xn_close`/`xn_cancel`/`xn_take_last_error` handle failures below)
/// returned its code with no record built — `xn_take_last_error` after one
/// of those was indistinguishable from "nothing has failed yet". That gap
/// was documented, deliberately, in three doc comments (this module's
/// [`xn_take_last_error`], `registry::Slot::last_error`,
/// `registry::with_engine`), all rewritten the run this function landed.
///
/// **Channel routing** is [`registry::store_error_record`]'s and is
/// documented there: `h_or_0` resolving to a live slot stores per-handle
/// (an `E_INVALID_ARG` on a live handle is that handle's own failure to
/// drain — API-REQ-27's handle-less list is only `open`/
/// `E_INVALID_HANDLE`/`E_BUSY`); anything else — `xn_open`'s sites, which
/// pass a literal `0`, and the genuinely handle-less codes, whose sites
/// also pass `0` on purpose — lands in the calling thread's channel,
/// drained with handle 0.
///
/// **Stage strings** are Appendix D's own two dispatch-layer names
/// ([`registry::STAGE_API_VALIDATE`] / [`registry::STAGE_API_DISPATCH`] —
/// see their doc comments), never the per-operation tags (`"render_png"`
/// etc.) engine-level failures carry: a rejection here failed *before* the
/// operation, and App D's worked examples for codes 1/12/14 use exactly
/// these stages. The `message` names the symbol and argument instead.
fn reject(h_or_0: XnHandle, code: XnCode, stage: &str, message: String) -> i32 {
    let err = XnError::new(code, stage, message);
    registry::store_error_record(h_or_0, err.record().to_string());
    err.code()
}

/// The shared tail of every symbol that answers with an engine-owned
/// [`XnBuf`]: resolve `h` against the registry, hold its slot `BUSY` for
/// the duration of the work (App L C.3's "`IDLE` to `BUSY` transition or
/// returns `E_BUSY`"), run `body` inside ARCH-REQ-12 panic containment
/// (stage `stage`), and hand back the bytes it produced.
///
/// **Why this is a function and not three copies.** [`xn_model_view`],
/// [`xn_render_png`] and [`xn_verify`] differ *only* in which `Engine`
/// method they call and what they name their stage; everything else —
/// slot acquisition, busy rejection, containment, the release of the slot
/// before the allocator is touched — is identical, and identical code that
/// is written out three times is code that drifts in two of them. This is
/// the same argument [`crate::open_guarded`]'s own doc comment already
/// makes for `xn_open` routing through it rather than re-wrapping
/// `Engine::open` in a parallel `call_guarded`.
///
/// **Ordering that is load-bearing, not incidental.** The bytes are built
/// while the slot is held `BUSY` and are moved out of the closure so that
/// the `XnBuf` allocation happens *after* `with_engine` has returned the
/// slot to `IDLE`. No borrow of the engine escapes the closure — which is
/// what lets the caller write through its raw out-parameter afterwards
/// without the slot still being locked underneath it.
///
/// Errors are the raw catalog `i32`s the C ABI returns:
/// `E_INVALID_HANDLE` / `E_BUSY` from [`registry::with_engine`], whatever
/// code the engine's own [`XnError`] carries, or `E_INTERNAL` for a
/// contained panic.
fn engine_bytes<F>(h: XnHandle, stage: &str, body: F) -> Result<Vec<u8>, i32>
where
    F: FnOnce(&mut Engine) -> Result<Vec<u8>, XnError>,
{
    let mut produced: Option<Vec<u8>> = None;
    registry::with_engine(h, stage, |engine| {
        match call_guarded_tagged(stage, || body(engine)) {
            Guarded::Ran(Ok(bytes)) => {
                produced = Some(bytes);
                BodyOutcome::Ok
            }
            Guarded::Ran(Err(err)) => BodyOutcome::Err(err),
            Guarded::Panicked(err) => BodyOutcome::Panicked(err),
        }
    })?;
    // `with_engine` returning `Ok` without the closure having set
    // `produced` is not reachable today; degrade to a catalog code rather
    // than reporting success with an empty buffer, which a caller would
    // read as a legitimately empty response.
    produced.ok_or_else(|| XnCode::Internal.as_i32())
}

/// [`engine_bytes`]'s two-output twin, for the one symbol whose `Engine`
/// method answers with a *pair* rather than a single buffer:
/// [`xn_serialize`], behind `xenon_core::engine::Engine::serialize`'s
/// `Result<(Vec<u8>, String), XnError>`.
///
/// **Why a second function and not a generalized N-buffer one.** App L
/// C.7 gives `serialize` no frozen result struct of its own; C.6.7's own
/// wording — "Outputs. (pptx bytes, loss-summary JSON) --- both or
/// neither" — is expressed in the header as two `XnBuf*` out-parameters
/// ([`xn_serialize`]'s own signature), not a new POD type. `xn_serialize`
/// is C.7's only two-buffer symbol, so a generic helper parameterized over
/// buffer count would have exactly one caller either way; this is the
/// second, narrower instance of [`engine_bytes`]'s pattern (slot
/// acquisition, containment, release-before-allocation) rather than a
/// speculative abstraction over a shape nothing else needs.
///
/// The second output is taken as `String` (matching `Engine::serialize`'s
/// own return type — JSON text, like every other symbol's single output)
/// and converted to bytes here, at the one call site, rather than pushing
/// `.into_bytes()` out to [`xn_serialize`] itself.
///
/// Same ordering guarantee as [`engine_bytes`]: both `Vec<u8>`s are moved
/// out of the closure, so the `XnBuf` allocations happen only after the
/// slot has returned to `IDLE`.
fn engine_two_outputs<F>(h: XnHandle, stage: &str, body: F) -> Result<(Vec<u8>, Vec<u8>), i32>
where
    F: FnOnce(&mut Engine) -> Result<(Vec<u8>, String), XnError>,
{
    let mut produced: Option<(Vec<u8>, Vec<u8>)> = None;
    registry::with_engine(h, stage, |engine| {
        match call_guarded_tagged(stage, || body(engine)) {
            Guarded::Ran(Ok((primary, secondary_json))) => {
                produced = Some((primary, secondary_json.into_bytes()));
                BodyOutcome::Ok
            }
            Guarded::Ran(Err(err)) => BodyOutcome::Err(err),
            Guarded::Panicked(err) => BodyOutcome::Panicked(err),
        }
    })?;
    // Same unreachable-today degrade as `engine_bytes`.
    produced.ok_or_else(|| XnCode::Internal.as_i32())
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
    // Every rejection below routes through `reject` with a literal `0`:
    // no handle exists during `xn_open`, so these are App L C.1's
    // handle-less failures, drained with handle 0 — see `reject`'s own doc
    // comment for the channel rule.
    if out.is_null() {
        return reject(
            0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_open: out is NULL".to_string(),
        );
    }
    // SAFETY: `out` is non-null by the check above and, by this function's
    // contract, points to writable, aligned storage for one `XnHandle`.
    unsafe { out.write(0) };

    if blobs.is_null() {
        return reject(
            0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_open: blobs is NULL".to_string(),
        );
    }
    if n_blobs == 0 || n_blobs > MAX_ATTACHMENTS {
        return reject(
            0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            format!(
                "xn_open: n_blobs {n_blobs} is outside the accepted range \
                 1..={MAX_ATTACHMENTS} (API-REQ-28 attachment ceiling)"
            ),
        );
    }
    if opts_json.is_null() {
        return reject(
            0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_open: opts_json is NULL".to_string(),
        );
    }
    // SAFETY: `opts_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let opts = match unsafe { c_str_arg(opts_json) } {
        Ok(s) => s,
        Err(_) => {
            return reject(
                0,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                "xn_open: opts_json is not valid UTF-8".to_string(),
            )
        }
    };

    let mut owned: Vec<Blob<'_>> = Vec::with_capacity(n_blobs);
    for index in 0..n_blobs {
        // SAFETY: `blobs` is non-null and, by contract, points to at least
        // `n_blobs` initialized `XnBlob` values; `index < n_blobs`, so
        // `add(index)` stays inside that allocation.
        let blob = unsafe { *blobs.add(index) };
        if blob.name.is_null() || blob.bytes.is_null() {
            let field = if blob.name.is_null() { "name" } else { "bytes" };
            return reject(
                0,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                format!("xn_open: blobs[{index}].{field} is NULL"),
            );
        }
        // Same ordering rule as `n_blobs` above: bound each per-blob length
        // *before* forming a slice over it, rather than trusting the
        // caller's contract alone once inside the unsafe block.
        // `MAX_ATTACHMENT_NAME_LEN` does that job for `name_len`; `len` (the
        // byte payload) has no such grammar ceiling, so it gets the
        // `isize::MAX` bound `from_raw_parts` itself requires.
        if blob.name_len == 0 || blob.name_len > MAX_ATTACHMENT_NAME_LEN {
            return reject(
                0,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                format!(
                    "xn_open: blobs[{index}].name_len {} is outside the accepted \
                     range 1..={MAX_ATTACHMENT_NAME_LEN} (API-REQ-28 name grammar)",
                    blob.name_len
                ),
            );
        }
        if blob.len > isize::MAX as usize {
            return reject(
                0,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                format!(
                    "xn_open: blobs[{index}].len {} exceeds isize::MAX",
                    blob.len
                ),
            );
        }
        // SAFETY: `name` is non-null and, by contract, points to
        // `name_len` readable bytes for the duration of this call;
        // `name_len` is bounded above.
        let name_bytes =
            unsafe { core::slice::from_raw_parts(blob.name.cast::<u8>(), blob.name_len) };
        let Ok(name) = core::str::from_utf8(name_bytes) else {
            return reject(
                0,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                format!("xn_open: blobs[{index}].name is not valid UTF-8"),
            );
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
        Err(err) => {
            // No handle exists yet for a failed `open` to have a slot of
            // its own -- App L C.1's handle-less half of the
            // `xn_take_last_error` channel, drained with `h_or_0 == 0`.
            registry::set_pending_error(err.record().to_string());
            return err.code();
        }
    };
    let handle = match registry::allocate(engine) {
        Ok(handle) => handle,
        Err(code) => {
            // Same handle-less case: the engine parsed fine but the slot
            // table is full. `registry::allocate` returns a bare catalog
            // code (no `Engine` involved to build an `XnError` from), so
            // one is synthesized here rather than left unrecorded.
            registry::set_pending_error(
                XnError::new(
                    XnCode::Resource,
                    "open",
                    "E_RESOURCE: handle slot table exhausted",
                )
                .record()
                .to_string(),
            );
            return code;
        }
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
/// **C.6.8's "cancel + bounded wait + generation bump + drop" is now real.**
/// On a `BUSY` slot, [`crate::registry::release`] bumps the same per-slot
/// cancel epoch [`xn_cancel`] does (so a caller no longer has to call
/// [`xn_cancel`] itself first to get graceful teardown — that used to be
/// the only way), then polls for the slot to leave `BUSY`, bounded by App
/// L C.1's 50 ms poll invariant ("no stage may run longer than 50 ms of
/// work between polls; this bounds both cancellation latency and
/// `xn_close` wait time"). A well-behaved in-flight operation notices the
/// bump at its next poll point and exits well inside that bound, and
/// `xn_close` then proceeds with the drop/generation-bump/free sequence
/// normally; an operation that polls nothing (see `xenon_core::cancel`'s
/// own module doc comment for which ones still don't) will not have
/// cleared `BUSY` by the deadline, and `xn_close` reports `E_BUSY` once
/// the bound is exceeded — the same code this function has always
/// returned for a busy slot. See [`crate::registry::release`]'s own doc
/// comment for the exact wait loop and the reasoning behind reporting
/// `E_BUSY` (rather than a new code) once the bound is exceeded.
#[allow(unsafe_code)] // `#[no_mangle]` itself trips the lint; see the doc comment above.
#[no_mangle]
pub extern "C" fn xn_close(h: XnHandle) -> i32 {
    match registry::release(h) {
        Ok(()) => XN_OK,
        // `registry::release` reports exactly two codes today
        // (E_INVALID_HANDLE from `resolve`, E_BUSY once the bounded wait is
        // exceeded — its own doc comment), and both are on API-REQ-27's
        // handle-less list, so their records drain with handle 0; a
        // double-close in a teardown loop parks a (harmless, latest-wins)
        // record rather than nothing, which is API-REQ-27's own "every
        // failure also records" rule, not an accident. The match keys on
        // the code rather than assuming, so a future `release` failure
        // mode this crate has not mapped passes through code-only instead
        // of being mislabeled.
        Err(code) if code == XnCode::InvalidHandle.as_i32() => reject(
            0,
            XnCode::InvalidHandle,
            registry::STAGE_API_DISPATCH,
            "xn_close: stale or unknown handle".to_string(),
        ),
        Err(code) if code == XnCode::Busy.as_i32() => reject(
            0,
            XnCode::Busy,
            registry::STAGE_API_DISPATCH,
            "xn_close: an operation was still in flight when the bounded \
             close wait expired"
                .to_string(),
        ),
        Err(code) => code,
    }
}

/// App L C.7/C.6.8:
/// ```c
/// int32_t xn_cancel(XnHandle h);  /* increments the slot's cancel epoch */
/// ```
///
/// App L C.6.8, verbatim: "increments the slot epoch; valid in every state
/// except CLOSED (`E_INVALID_HANDLE`); returns `XN_OK` even when idle
/// (no-op by construction)". [`crate::registry::cancel`] is the real thing
/// this wraps: it resolves `h` the same way every other symbol does (a
/// stale, closed, or invented handle is `E_INVALID_HANDLE`, never
/// dereferenced — see [`xn_close`] on why that is a defined outcome) and
/// then bumps the exact [`xenon_core::cancel::CancelHandle`] epoch
/// [`xenon_core::engine::Engine::cancel_handle`] itself hands out for that
/// slot's engine — see [`crate::abi`]'s own module doc comment for why that
/// is the SAME counter and not a second, FFI-local one.
///
/// **This function is not an `unsafe fn`, for the identical reason
/// [`xn_close`] is not one**: it takes only an `XnHandle`, no pointer, so
/// there is no caller contract to violate. It still carries
/// `#[allow(unsafe_code)]` for the same `#[no_mangle]`-trips-the-lint
/// reason [`xn_close`]'s own doc comment explains.
///
/// **Does not take the `IDLE`-to-`BUSY` transition, on purpose.** App L
/// C.3 lists `xn_cancel` (with `xn_take_last_error` and `xn_close`) among
/// the three calls exempt from it, and this symbol is the reason that
/// exemption exists: cancelling a `BUSY` slot's in-flight operation is the
/// entire point, so `xn_cancel` must not block behind the same lock that
/// operation is holding for its own duration. [`crate::registry::cancel`]
/// never touches the slot's engine mutex at all — see its own doc comment
/// for the separately-locked cell that makes this true — so `xn_cancel`
/// returns immediately whether the slot is `IDLE` or `BUSY`, and reports
/// `XN_OK` either way (C.6.8's "even when idle" clause, satisfied by
/// construction: there is no idle-vs-busy branch in this function at all).
///
/// **What a caller gets from this symbol, and what it still does not.**
/// Bumping the epoch is directly observable in Rust (a second
/// `Engine::cancel_handle()` clone sees the same bump) and is now also
/// observed by [`xn_verify`] and [`xn_serialize`], each of which polls a
/// token snapshotted from the same handle — see [`xn_verify`]'s and
/// [`xn_serialize`]'s own doc comments for their poll granularity.
/// [`xn_render_png`] does not poll anything today, so calling `xn_cancel`
/// on a handle mid-`xn_render_png` does not interrupt that call; it runs to
/// completion and the bumped epoch is simply there, unread, when the next
/// operation on that handle starts (also a no-op, by the same "operation
/// snapshots at entry" rule that makes idle cancellation harmless — see
/// `xenon_core::cancel`'s own module doc comment).
///
/// # Safety
/// `h` needs no guarantees at all — see [`xn_close`] on why.
#[allow(unsafe_code)] // `#[no_mangle]` itself trips the lint; see `xn_close`'s own comment.
#[no_mangle]
pub extern "C" fn xn_cancel(h: XnHandle) -> i32 {
    match registry::cancel(h) {
        Ok(()) => XN_OK,
        // Same shape and reasoning as `xn_close`'s arms: `registry::cancel`
        // fails only through `resolve` today (E_INVALID_HANDLE, a
        // spec-listed handle-less failure — drained with handle 0);
        // anything else passes through code-only rather than mislabeled.
        Err(code) if code == XnCode::InvalidHandle.as_i32() => reject(
            0,
            XnCode::InvalidHandle,
            registry::STAGE_API_DISPATCH,
            "xn_cancel: stale or unknown handle".to_string(),
        ),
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
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_model_view: out_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    if query_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_model_view: query_json is NULL".to_string(),
        );
    }
    // SAFETY: `query_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let query = match unsafe { c_str_arg(query_json) } {
        Ok(s) => s,
        Err(_) => {
            return reject(
                h,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                "xn_model_view: query_json is not valid UTF-8".to_string(),
            )
        }
    };

    let json = match engine_bytes(h, "model_view", |engine| {
        engine.model_view(query).map(String::into_bytes)
    }) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(json)) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_slide_count(XnHandle h, uint32_t* out);
/// ```
///
/// App L C.6's introspection group: writes the deck's slide count — the
/// length of `xenon_core::engine::Engine::ordered_slide_part_names`'s
/// list, i.e. true `p:sldIdLst` presentation order where that resolves —
/// through `out`.
///
/// **The index space this number describes.** API-REQ-4/5 freezes
/// "indexes are 0-based everywhere", so a count of `n` means
/// [`xn_render_png`] accepts `0..=n-1` and reports `E_RANGE` for `n`. That
/// correspondence is not a convention this boundary maintains by hand:
/// `Engine::slide_count` and `Engine::render_png` index the same list from
/// the same derivation one crate down (that method's own doc comment gives
/// the reasoning), so the two answers cannot disagree about how many
/// slides exist even for a deck where the presentation-order resolution
/// falls back to the lexicographic stopgap.
///
/// **Overwrite semantics.** `*out` is set to `0` before any work happens
/// and is written with the real count only on the success path — App L
/// C.3's "zeroing of out-buffers" precondition, applied to a scalar
/// out-parameter. This matters more here than it looks: `0` is a
/// *plausible* slide count, so a caller that reused a `uint32_t` across
/// two calls and ignored the return code would otherwise act on the
/// previous document's count. Zeroing does not make ignoring the return
/// code correct; it makes the failure mode "acts on an empty deck" rather
/// than "acts on the wrong deck".
///
/// **No error path of its own beyond the boundary checks.**
/// `Engine::slide_count` is infallible (`-> u32`), so the only codes this
/// function can return are `E_INVALID_ARG` (null `out`),
/// `E_INVALID_HANDLE` / `E_BUSY` from the registry, and `E_INTERNAL` for a
/// panic contained by [`call_guarded_tagged`]. It is still routed through
/// `call_guarded_tagged` rather than called directly, because "infallible" is a
/// statement about `Engine::slide_count`'s signature, not about the
/// presentation-part XML parsing it performs underneath — ARCH-REQ-12
/// containment is exactly for the case where a transitive dependency
/// panics somewhere this crate does not control.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out` is non-null, well-aligned, and points to writable storage for
///   one `uint32_t` (4 bytes). Null is detected and reported as
///   `E_INVALID_ARG`; misaligned or dangling is undefined behavior.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_slide_count(h: XnHandle, out: *mut u32) -> i32 {
    if out.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_slide_count: out is NULL".to_string(),
        );
    }
    // SAFETY: `out` is non-null by the check above and, by this function's
    // contract, points to writable, aligned storage for one `u32`.
    unsafe { out.write(0) };

    let mut count: u32 = 0;
    let outcome = registry::with_engine(h, "slide_count", |engine| {
        match call_guarded_tagged("slide_count", || Ok(engine.slide_count())) {
            Guarded::Ran(Ok(n)) => {
                count = n;
                BodyOutcome::Ok
            }
            Guarded::Ran(Err(err)) => BodyOutcome::Err(err),
            Guarded::Panicked(err) => BodyOutcome::Panicked(err),
        }
    });
    if let Err(code) = outcome {
        return code;
    }
    // SAFETY: same justification as the zeroing write above; `out` has not
    // been invalidated in between (nothing here can free caller memory).
    unsafe { out.write(count) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_render_png(XnHandle h, uint32_t slide,
///                       const char* opts_json, XnBuf* out_png);
/// ```
///
/// App L C.6.3's render surface: rasterizes one slide through the real
/// pipeline (`xenon_core::engine::Engine::render_png`, which is the same
/// `render_slide_png_with_theme` entry point `xenon render --format png`
/// reaches, under App K B.10's pinned encoder settings) and writes the PNG
/// bytes into an engine-owned buffer at `*out_png`, which the caller must
/// release with [`crate::buf::xn_free_buf`].
///
/// **`slide` is 0-based**, per API-REQ-4/5's "indexes are 0-based
/// everywhere (frozen)" — deliberately the opposite base from `xenon
/// render --slide N`, which is SPEC-11 CLI ergonomics. `uint32_t` in the
/// header maps to `u32` here, which is also `Engine::render_png`'s own
/// parameter type, so there is no width conversion at this boundary to get
/// wrong.
///
/// **`opts_json` is a real, parsed argument**, not an accepted-and-ignored
/// one: `Engine::render_png` reads `"scale"` out of it (App K B.52's
/// decimal grammar, `(0, 16.0]`, in both the JSON-number and JSON-string
/// spellings SPEC-07's own chapter uses) and ignores unknown fields per
/// API-REQ-28. `"{}"` is the no-options form; a non-object envelope is
/// `E_INVALID_ARG` rather than silently treated as `{}`.
///
/// **Overwrite semantics.** `*out_png` is set to the all-zero buffer
/// before any work happens and is written with a real buffer only on the
/// success path — the same rule, for the same two reasons, that
/// [`xn_model_view`]'s own doc comment sets out: a failed call never
/// leaves a pointer from a previous successful call in a reused `XnBuf`
/// variable, and `xn_free_buf` on the out-parameter after a failure is a
/// no-op by the header's own `{0}` rule, so cleanup paths can be
/// unconditional. That is exactly the idiom App F's C example relies on.
///
/// **`E_CANCELLED` is unreachable**, though App L C.6.3 lists it — not for
/// lack of a cancel epoch any more ([`xn_cancel`] bumps a real one against
/// this same handle), but because `Engine::render_png` itself has no poll
/// point to observe it. See this module's own doc comment for the full
/// account. No `xn_render_png` call can be interrupted; it runs to
/// completion.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out_png` is non-null, well-aligned, and points to writable storage
///   for one [`XnBuf`] (24 bytes on a 64-bit target). Null is detected and
///   reported as `E_INVALID_ARG`; misaligned or dangling is undefined
///   behavior.
/// * `opts_json` is either null (reported as `E_INVALID_ARG`) or a
///   NUL-terminated UTF-8 string that stays valid for the call.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_png` and must release it
/// exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_render_png(
    h: XnHandle,
    slide: u32,
    opts_json: *const c_char,
    out_png: *mut XnBuf,
) -> i32 {
    if out_png.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_render_png: out_png is NULL".to_string(),
        );
    }
    // SAFETY: `out_png` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_png.write(buf::empty()) };

    if opts_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_render_png: opts_json is NULL".to_string(),
        );
    }
    // SAFETY: `opts_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let opts = match unsafe { c_str_arg(opts_json) } {
        Ok(s) => s,
        Err(_) => {
            return reject(
                h,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                "xn_render_png: opts_json is not valid UTF-8".to_string(),
            )
        }
    };

    let png = match engine_bytes(h, "render_png", |engine| engine.render_png(slide, opts)) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_png.write(buf::alloc(png)) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_verify(XnHandle h, const char* opts_json, XnBuf* out_json);
/// ```
///
/// App L C.6.4's verification surface: runs the detector set
/// `xenon_core::verify` ships over the already-open document and writes
/// SPEC-06's Report as canonical JSON into an engine-owned buffer at
/// `*out_json`, which the caller must release with
/// [`crate::buf::xn_free_buf`]. Nothing is re-opened and nothing is
/// mutated (C.6.4: "Never mutates").
///
/// **What a clean report from this symbol does and does not entitle a C
/// caller to conclude.** SPEC-06's diagnostic-class registry is nine
/// classes wide; `xenon_core::engine::Engine::verify`'s own doc comment
/// states that the code behind it implements eight of them (every class
/// except `overflow`, DX-A1, blocked on `xenon-layout`'s own missing real
/// font ascent/descent/line-height measurement) with all three oracle
/// sections still reporting `not_run`. Exposing the operation here does
/// not widen that and must not be read as widening it: an empty
/// `diagnostics` array from this call is a statement about the eight
/// detectors that ran, not a clean bill of health against all nine.
/// Unlike that oracle gap, though, C.6.4's own note ("absence-of-finding
/// vs absence-of-looking must be distinguishable downstream") **is**
/// satisfied for `overflow`, and for `autofit-mismatch` too (one of
/// Appendix E's widening classes, outside SPEC-06's own nine, with the
/// identical missing-detector gap): the report's `skipped_detectors[]`
/// names both, as `"overflow:not_implemented"` and
/// `"autofit-mismatch:not_implemented"`, on every real call this symbol
/// makes (it exposes no `checks` filter of its own, so a `":filtered"`
/// entry can never appear here), and this symbol forwards that field
/// byte-for-byte as part of the canonical report it writes to
/// `*out_json` -- proven against the real bytes this exact C ABI call
/// produces, not merely against `xenon-core`'s own Rust-level report, by
/// `c_abi_verify_names_the_unimplemented_classes_in_skipped_detectors_across_the_c_boundary`
/// in this crate's own `tests/c_abi.rs`. **Stated plainly, not
/// overclaimed**: `xenon_core::verify`'s own `UNIMPLEMENTED_CLASSES` doc
/// comment names both classes, and a workspace-wide grep this round for
/// any `DiagnosticClass` variant constructed nowhere outside
/// `xenon-verify`'s own boilerplate found none left undisclosed -- the
/// property C.6.4 warns about is genuinely, fully closed for both classes
/// this workspace currently cannot detect, not just for `overflow` as a
/// previous round's note here narrowed the claim to.
///
/// **Content problems are never errors here** (API-REQ-16, restated by
/// C.6.4). A deck full of defects returns `XN_OK` with the defects *in the
/// report*; the only failures this call has of its own are a malformed
/// `opts_json` envelope and cancellation. C.6.4 also lists `E_RESOURCE` and
/// `E_CANCELLED`; `E_RESOURCE` is not reachable, for the reason
/// `Engine::verify`'s own doc comment gives, but **`E_CANCELLED` now is**:
/// `Engine::verify` snapshots a token from `Engine::cancel_handle()` at
/// entry and polls it once per slide (`xenon_core::verify::
/// verify_package_cancellable`'s `"verify.slide_boundary"` poll point), so
/// an [`xn_cancel`] call against this same handle from another thread,
/// racing an in-flight `xn_verify`, can stop it there and return the
/// catalog's `E_CANCELLED` (code 5) — with the real `start_epoch`/
/// `observed_epoch` pair in the record [`xn_take_last_error`] recovers
/// afterward. A single-threaded caller cannot observe this: nothing bumps
/// the epoch between this call's entry and its own single-threaded return.
///
/// **Overwrite semantics** are [`xn_model_view`]'s, verbatim and for the
/// same reasons: `*out_json` is zeroed before any work and filled only on
/// success.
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
/// * `opts_json` is either null (reported as `E_INVALID_ARG`) or a
///   NUL-terminated UTF-8 string that stays valid for the call.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_json` and must release
/// it exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_verify(
    h: XnHandle,
    opts_json: *const c_char,
    out_json: *mut XnBuf,
) -> i32 {
    if out_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_verify: out_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    if opts_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_verify: opts_json is NULL".to_string(),
        );
    }
    // SAFETY: `opts_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let opts = match unsafe { c_str_arg(opts_json) } {
        Ok(s) => s,
        Err(_) => {
            return reject(
                h,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                "xn_verify: opts_json is not valid UTF-8".to_string(),
            )
        }
    };

    let report = match engine_bytes(h, "verify", |engine| {
        engine.verify(opts).map(String::into_bytes)
    }) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(report)) };
    XN_OK
}

/// App L C.7/C.3:
/// ```c
/// int32_t xn_take_last_error(XnHandle h_or_0, XnBuf* out_json);
/// ```
///
/// App L C.1's structured-error retrieval surface, finally consumed by a
/// real caller: every function above builds a full API-REQ-27 record
/// (`error_version`, `code`, `name`, `stage`, `message`, `details` —
/// [`XnError::record`]) on failure, and until this symbol existed nothing
/// outside `xenon-core`'s own tests ever read it back — `xenon_core::
/// error`'s module doc comment names the exact grep
/// (`grep -rn "XnError" crates/xenon-cli/src/`) and its empty result; the
/// same is true of every crate above `xenon-core` before this run, checked
/// again for this symbol's own sake: `grep -rn "\.record()" crates/
/// --include=*.rs | grep -v error.rs` returns matches only inside
/// `xenon-core`'s own `src/`/`tests/` files, none in `xenon-ffi`.
///
/// **"take" means drained, not peeked** (App L C.6.8: "drains"). A second
/// call with no intervening failure returns `XN_OK` with an empty (`len ==
/// 0`) buffer — C.6.8's own words, "empty record (len 0) if none" — never
/// re-reports the same record twice. [`crate::registry::take_last_error`]
/// and [`crate::registry::take_pending_error`] both do this with
/// `Option::take`, not a clone/peek.
///
/// **Storage: per-handle, never a shared global.** `h_or_0 != 0` drains
/// that exact handle's own slot-scoped cell
/// ([`registry::take_last_error`]) — two live handles cannot clobber each
/// other's record because each has its own cell, not a shared one keyed by
/// nothing. `h_or_0 == 0` drains the calling thread's own channel instead
/// ([`registry::take_pending_error`]) — App L C.1's documented exception
/// for "failures where no usable handle exists (`xn_open`,
/// `E_INVALID_HANDLE`, `E_BUSY`)", i.e. exactly the failures that have no
/// slot to have been stored in per-handle in the first place. See
/// `registry::Slot`'s own `last_error` field doc comment for the full
/// design rationale and for `registry`'s private `PENDING_ERROR`
/// thread-local's complementary half.
///
/// **Every failure path in this module now stores a record** — the
/// paragraph this one replaces documented the raw precondition checks
/// (null pointers, non-UTF-8 `const char*` arguments, `xn_open`'s blob
/// grammar, an unresolvable handle) as a known gap that returned a bare
/// catalog `i32` with nothing to drain afterward. Closed, this run, per
/// API-REQ-27's "every failure also records a structured error". The full
/// routing, by failure kind:
///
/// * engine-level failures: per-handle, via [`registry::with_engine`]'s
///   own storing of the record before collapsing it to a catalog code
///   (unchanged);
/// * raw argument-validation failures (`E_INVALID_ARG` from a null
///   pointer, non-UTF-8 string, or blob-grammar violation): built at the
///   rejection site via [`reject`], stored against the call's own handle
///   when one resolves, thread-locally otherwise — [`xn_open`]'s always
///   go thread-local (no handle exists yet), alongside its `open_guarded`
///   failure and slot-table exhaustion (unchanged);
/// * `E_INVALID_HANDLE` and `E_BUSY`, wherever they arise
///   ([`registry::with_engine`]'s dispatch rejections, [`xn_close`]'s
///   two failure codes, [`xn_cancel`], this function's own bad-handle
///   case): thread-local always, because API-REQ-27's handle-less list
///   names exactly these ("held thread-locally and drained with
///   handle 0");
/// * a `POISONED` slot's `E_INTERNAL` rejection: per-handle, but only
///   into an empty cell, so the original contained-panic record is never
///   clobbered by its own aftermath — [`registry::with_engine`]'s doc
///   comment carries that judgment call.
///
/// # Safety
///
/// * `out_json` is non-null, well-aligned, and points to writable storage
///   for one [`XnBuf`]. Null is detected and reported as `E_INVALID_ARG`;
///   misaligned or dangling is undefined behavior.
/// * `h_or_0` is either `0` (drains the calling thread's handle-less
///   channel) or a value obtained from [`xn_open`]. An invented or stale
///   non-zero handle is reported as `E_INVALID_HANDLE`, the same as every
///   other handle-taking symbol in this module — see [`xn_close`] on why
///   that is a defined outcome rather than a safety obligation on the
///   caller.
///
/// On success the caller takes ownership of `*out_json` and must release it
/// exactly once with [`crate::buf::xn_free_buf`]; an empty (`len == 0`)
/// success is the documented "nothing pending" case, and freeing it is the
/// header's own no-op.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_take_last_error(h_or_0: XnHandle, out_json: *mut XnBuf) -> i32 {
    if out_json.is_null() {
        // Yes, even the retrieval symbol's own failures record (API-REQ-27
        // has no exemption for it): routed against `h_or_0` itself, so a
        // caller that passed a live handle and a null buffer drains this
        // with that handle, and one that passed 0 drains it with 0.
        return reject(
            h_or_0,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_take_last_error: out_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    let record = if h_or_0 == 0 {
        registry::take_pending_error()
    } else {
        match registry::take_last_error(h_or_0) {
            Ok(record) => record,
            // Same shape as `xn_cancel`'s arm: `registry::take_last_error`
            // fails only through `resolve` (E_INVALID_HANDLE, spec-listed
            // handle-less), so the caller's NEXT drain — with handle 0,
            // where a failed non-zero handle leaves them — reports the
            // forged/stale handle rather than nothing.
            Err(code) if code == XnCode::InvalidHandle.as_i32() => {
                return reject(
                    0,
                    XnCode::InvalidHandle,
                    registry::STAGE_API_DISPATCH,
                    "xn_take_last_error: stale or unknown handle".to_string(),
                )
            }
            Err(code) => return code,
        }
    };

    if let Some(record) = record {
        // SAFETY: same justification as the zeroing write above.
        unsafe { out_json.write(buf::alloc(record.into_bytes())) };
    }
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_compile_timeline(XnHandle h, uint32_t slide, XnBuf* out_json);
/// ```
///
/// App L C.6.5's animation surface: compiles `slide`'s `p:timing` block
/// through `xenon_core::engine::Engine::compile_timeline` (which reaches
/// the real `xenon-anim` compiler) and writes the Timeline IR JSON
/// (`ir-0.1`; see that method's own doc comment for exactly which fraction
/// of Appendix E §3's schema this emitter fills) into an engine-owned
/// buffer at `*out_json`, which the caller must release with
/// [`crate::buf::xn_free_buf`].
///
/// **`slide` is 0-based**, the same App L C.6/API-REQ-4/5 convention
/// [`xn_render_png`] and [`xn_slide_count`] already use: true presentation
/// order (`p:sldIdLst` resolved through the rel graph), the same list
/// [`xn_slide_count`] reports the length of.
///
/// **Compilation itself never fails.** `Engine::compile_timeline`'s own
/// `# Errors` note states the only reachable code from this boundary is
/// `E_RANGE` (an out-of-range `slide`); an unresolvable animation target,
/// an unmapped timing element, or a slide part that will not parse or lift
/// all surface as diagnostics *inside* the returned IR document rather
/// than as a failed call — App L C.6.5: "broken targets are diagnostics
/// inside the IR envelope, not errors (AC-REQ-2)".
///
/// **Overwrite semantics** are [`xn_model_view`]'s, verbatim and for the
/// same reasons: `*out_json` is zeroed before any work and filled only on
/// success.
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
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_json` and must release it
/// exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_compile_timeline(h: XnHandle, slide: u32, out_json: *mut XnBuf) -> i32 {
    if out_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_compile_timeline: out_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    let json = match engine_bytes(h, "compile_timeline", |engine| {
        engine.compile_timeline(slide).map(String::into_bytes)
    }) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(json)) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_apply_transaction(XnHandle h, const char* txn_json,
///                              XnBuf* out_result_json);
/// ```
///
/// App L C.6.6's mutation entry point: parses and applies `txn_json`
/// through `xenon_core::engine::Engine::apply_transaction` — DM-REQ-17's
/// frozen three (`set_run_text`, `set_shape_transform`, `reset_all`) plus
/// the twenty added under its own growth rule (shape insert/delete/
/// duplicate/group/ungroup, run and paragraph insert/delete, run style,
/// paragraph alignment and bullets, shape fill/line/shadow, z-order, run
/// hyperlink, slide background, title, and slide add; see
/// `xenon_core::transaction::OP_SET_VERSION` for the list) — and writes
/// the result
/// JSON (App L C.6.6's own shape: `{result_version,
/// applied:[{op,target?,created?}], dirty_parts}`) into an
/// engine-owned buffer at `*out_result_json`, which the caller must
/// release with [`crate::buf::xn_free_buf`].
///
/// **Atomicity crosses this boundary unchanged.** `Engine::apply_transaction`
/// snapshots the document and the API-REQ-17 log before running any op and
/// restores both on any failure (DM-REQ-18, "no partial state is
/// observable from any read accessor"); this symbol adds nothing to that
/// guarantee and removes nothing from it — a rejected transaction through
/// this C entry point leaves [`xn_last_changeset`] and [`xn_serialize`]
/// exactly as they were before the call.
///
/// **`E_MUTATION_REJECTED` (catalog 8) does NOT carry its per-op detail
/// through `*out_result_json`.** App L C.6.6: "on `E_MUTATION_REJECTED`
/// the same shape returns *in the error record's details*" — and that is
/// where it goes: `*out_result_json` is left zeroed on every failure path,
/// including this one, exactly like every other `XnBuf`-returning symbol
/// in this module, and the per-op detail rides the API-REQ-27 record
/// instead, drained afterward through [`xn_take_last_error`] with this
/// same handle (`tests/c_abi.rs`'s
/// `c_abi_apply_transaction_rejection_detail_is_retrievable_via_xn_take_last_error`
/// proves the round trip against the real symbols). An earlier revision of
/// this paragraph said the detail was unreachable "until that symbol
/// exists" — it exists, and has since the same run that added this symbol.
///
/// **Overwrite semantics** are [`xn_model_view`]'s, verbatim and for the
/// same reasons: `*out_result_json` is zeroed before any work and filled
/// only on success.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out_result_json` is non-null, well-aligned, and points to writable
///   storage for one [`XnBuf`] (24 bytes on a 64-bit target). Null is
///   detected and reported as `E_INVALID_ARG`; misaligned or dangling is
///   undefined behavior.
/// * `txn_json` is either null (reported as `E_INVALID_ARG`) or a
///   NUL-terminated UTF-8 string that stays valid for the call.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_result_json` and must
/// release it exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_apply_transaction(
    h: XnHandle,
    txn_json: *const c_char,
    out_result_json: *mut XnBuf,
) -> i32 {
    if out_result_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_apply_transaction: out_result_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_result_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_result_json.write(buf::empty()) };

    if txn_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_apply_transaction: txn_json is NULL".to_string(),
        );
    }
    // SAFETY: `txn_json` is non-null by the check above; the rest is this
    // function's documented contract on the caller.
    let txn = match unsafe { c_str_arg(txn_json) } {
        Ok(s) => s,
        Err(_) => {
            return reject(
                h,
                XnCode::InvalidArg,
                registry::STAGE_API_VALIDATE,
                "xn_apply_transaction: txn_json is not valid UTF-8".to_string(),
            )
        }
    };

    let result = match engine_bytes(h, "apply_transaction", |engine| {
        engine.apply_transaction(txn).map(String::into_bytes)
    }) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_result_json.write(buf::alloc(result)) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_last_changeset(XnHandle h, XnBuf* out_json);
/// ```
///
/// App L C.6.6's read side of the mutation surface: writes the API-REQ-17
/// session log — everything mutated since [`xn_open`], or since the last
/// `reset_all` transaction dispatched through [`xn_apply_transaction`] —
/// into an engine-owned buffer at `*out_json`, which the caller must
/// release with [`crate::buf::xn_free_buf`]. Never mutates; an empty log
/// (`touches:[]`, `structure:[]`) on a freshly opened handle is the
/// documented "nothing recorded yet" case, not a failure.
///
/// **This is `xenon_core::engine::Engine::last_changeset_json`, not the
/// typed `Engine::last_changeset`.** The typed accessor returns
/// `&ChangeSet`, a Rust reference that cannot itself cross a C boundary —
/// see that method's own doc comment for why, and `Engine::
/// last_changeset_json`'s for the JSON body this symbol actually sends.
///
/// **What that JSON is, and, just as importantly, what it is NOT.** It is
/// a direct projection of `ChangeSet`'s own two public logs (`touches[]`:
/// `{part, node_path}`, `node_path` JSON `null` for a whole-part touch;
/// `structure[]`: one object per structural record, a `"kind"` field
/// naming which — `part_added`, `part_removed`, `part_renamed`,
/// `rel_added`, `rel_removed`, `content_type_changed`) plus a
/// `record_count`. It is **not** App. F/L's `-> String` listing's App. E
/// `changeset` envelope (`{transactions, serialized, loss_summary}`): no
/// `txn_id`/`seq` counter exists anywhere in this workspace to build a
/// `transactions[]` entry from ([`xn_apply_transaction`]'s own doc comment
/// names the identical gap on the write side), and `serialized`/
/// `loss_summary` are only meaningful relative to an [`xn_serialize`] call
/// this read has no correlation with — computing either here would mean a
/// *read* symbol fabricating a fact about a *different* call it cannot see.
/// `Engine::last_changeset_json`'s own doc comment (and `crate::engine`'s
/// module-level one) carry the full, itemized accounting; this symbol
/// changes none of it, only crosses it.
///
/// **Overwrite semantics** are [`xn_model_view`]'s, verbatim and for the
/// same reasons: `*out_json` is zeroed before any work and filled only on
/// success. Unlike every other `XnBuf`-returning symbol in this module,
/// there is no argument-validation failure mode here at all beyond the
/// boundary check below: `Engine::last_changeset_json` is infallible
/// (`-> String`, not `-> Result<..>`), so the only codes this function can
/// return are `E_INVALID_ARG` (null `out_json`), `E_INVALID_HANDLE` /
/// `E_BUSY` from the registry, and `E_INTERNAL` for a panic
/// [`call_guarded_tagged`] contains — the same reasoning [`xn_slide_count`]'s own
/// doc comment gives for routing an infallible `Engine` method through
/// containment anyway.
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
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of `*out_json` and must release it
/// exactly once with [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_last_changeset(h: XnHandle, out_json: *mut XnBuf) -> i32 {
    if out_json.is_null() {
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            "xn_last_changeset: out_json is NULL".to_string(),
        );
    }
    // SAFETY: `out_json` is non-null by the check above and, by this
    // function's contract, points to writable, aligned `XnBuf` storage.
    unsafe { out_json.write(buf::empty()) };

    let json = match engine_bytes(h, "last_changeset", |engine| {
        Ok(engine.last_changeset_json().into_bytes())
    }) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing write above.
    unsafe { out_json.write(buf::alloc(json)) };
    XN_OK
}

/// App L C.7:
/// ```c
/// int32_t xn_serialize(XnHandle h, XnBuf* out_pptx, XnBuf* out_loss_json);
/// ```
///
/// App L C.6.7's serialize surface: re-emits the session's current document
/// through `xenon_core::engine::Engine::serialize` and writes the two
/// outputs C.6.7 names — "Outputs. (pptx bytes, loss-summary JSON) ---
/// both or neither" — into two separate engine-owned buffers, `*out_pptx`
/// and `*out_loss_json`, each of which the caller must release with
/// [`crate::buf::xn_free_buf`] independently (two calls, not one).
///
/// **Only the zero-edit round trip today — stated here, not just one crate
/// down.** See `Engine::serialize`'s own doc comment for the full,
/// itemized scope line: no dirty-part *merge* rewriting (a mutated
/// engine's `serialize` still returns real edited bytes through this
/// symbol, but only because each mutation primitive behind
/// [`xn_apply_transaction`] already re-saved the whole package — this call
/// does not itself merge anything), and no loss detector — `*out_loss_json`
/// is always the fixed
/// `{"explained":[],"unexplained":[],"detector":"not-run",
/// "mode":"unedited-verbatim"}` payload, which names its own non-execution
/// so a caller cannot mistake it for a clean detector run. App L C.6.7's
/// zero-silent-loss `E_SERIALIZE` gate is therefore reachable from this
/// symbol only through the writer's own format ceilings, never through a
/// detected loss, because nothing here ever detects one.
///
/// **`E_CANCELLED` (App L C.6.7's own list) is reachable through this
/// symbol.** `Engine::serialize` snapshots a token from
/// `Engine::cancel_handle()` at entry and polls it once per still-clean
/// member as it copies each one's raw bytes forward (`xenon_opc::writer::
/// reserialize_unedited_cancellable`'s poll point). An [`xn_cancel`] call
/// against this same handle from another thread, racing an in-flight
/// `xn_serialize`, can stop the copy loop there: no bytes are emitted (both
/// out-parameters stay the all-zero buffer written below), and the return
/// code is the catalog's `E_CANCELLED` (code 5) with the real
/// `start_epoch`/`observed_epoch` pair recoverable afterward through
/// [`xn_take_last_error`]. A single-threaded caller cannot observe this:
/// nothing bumps the epoch between this call's entry and its own
/// single-threaded return.
///
/// **Overwrite semantics, doubled.** Both `*out_pptx` and `*out_loss_json`
/// are set to the all-zero buffer before any work happens and are written
/// with real buffers only on the success path — [`xn_model_view`]'s own
/// two reasons, applied to two out-parameters instead of one: a failed
/// call never leaves either buffer holding a pointer from a previous
/// successful call, and `xn_free_buf` on either out-parameter after a
/// failure is a no-op by the header's own `{0}` rule. "Both or neither" is
/// what makes this safe rather than merely convenient: `Engine::serialize`
/// returns one `Result<(Vec<u8>, String), XnError>`, so there is no code
/// path in which this function fills one buffer and leaves the other
/// genuinely empty on success.
///
/// # Safety
///
/// The caller must uphold ALL of the following for the duration of the
/// call:
///
/// * `out_pptx` and `out_loss_json` are each non-null, well-aligned, and
///   point to writable storage for one [`XnBuf`] (24 bytes on a 64-bit
///   target) — two DISTINCT storage locations; passing the same address
///   for both is not a supported call shape, and this function cannot
///   detect that aliasing. A null in either position is detected and
///   reported as `E_INVALID_ARG`; misaligned or dangling is undefined
///   behavior.
/// * `h` needs no guarantees at all — see [`xn_close`] on why.
///
/// On success the caller takes ownership of both `*out_pptx` and
/// `*out_loss_json` and must release each exactly once with
/// [`crate::buf::xn_free_buf`].
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_serialize(
    h: XnHandle,
    out_pptx: *mut XnBuf,
    out_loss_json: *mut XnBuf,
) -> i32 {
    if out_pptx.is_null() || out_loss_json.is_null() {
        let field = if out_pptx.is_null() {
            "out_pptx"
        } else {
            "out_loss_json"
        };
        return reject(
            h,
            XnCode::InvalidArg,
            registry::STAGE_API_VALIDATE,
            format!("xn_serialize: {field} is NULL"),
        );
    }
    // SAFETY: both are non-null by the check above and, by this function's
    // contract, point to writable, aligned, DISTINCT `XnBuf` storage.
    unsafe {
        out_pptx.write(buf::empty());
        out_loss_json.write(buf::empty());
    }

    let (pptx, loss_json) = match engine_two_outputs(h, "serialize", |engine| engine.serialize()) {
        Ok(pair) => pair,
        Err(code) => return code,
    };
    // SAFETY: same justification as the zeroing writes above.
    unsafe {
        out_pptx.write(buf::alloc(pptx));
        out_loss_json.write(buf::alloc(loss_json));
    }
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
