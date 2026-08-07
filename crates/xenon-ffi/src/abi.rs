//! This run's (SPEC-02 round 3) first real `extern "C"` symbol,
//! `xn_open_and_slide_count` --- ARCH-REQ-16's ABI surface, for real,
//! ahead of the full App L C.7 slot registry.
//!
//! Round 2 landed [`crate::guard::call_guarded`] (ARCH-REQ-12's
//! `catch_unwind` seam) but its own honest scope note said there was "no
//! real foreign-language call across which an actual unguarded unwind
//! could be demonstrated" --- every existing test called `call_guarded`
//! (or [`crate::open_guarded`]) as a plain safe Rust function, never
//! through a genuine C-ABI-calling-convention frame, because zero
//! `extern "C"` items existed anywhere in this crate (this crate's own
//! predecessor `lib.rs` doc comment said so explicitly: "no `extern "C"`
//! symbols exist yet").
//!
//! `xn_open_and_slide_count` below is a real `#[no_mangle] pub unsafe
//! extern "C" fn`: rustc compiles it under the platform C calling
//! convention regardless of who calls it (same-crate Rust code, a linked
//! C caller, or a `dlopen`'d foreign process) --- there is no separate
//! "fast path" generated for an intra-crate caller. Unwinding across such
//! a frame is undefined behavior independent of how it is reached, so
//! proving [`call_guarded`] contains a panic *here* (this module's own
//! test suite does, via a genuine indirect call through a raw function
//! pointer typed exactly as a foreign caller would see it) closes round
//! 2's own honest gap rather than rehearsing the same Rust-level-only
//! proof a second time.
//!
//! **Deliberately not one of the frozen fourteen.** spec07.tex's
//! "Interfaces" section names the real v0.1 C ABI surface verbatim:
//! `xn_get_library_info, xn_open, xn_take_last_error, xn_close,
//! xn_cancel, xn_slide_count, xn_model_view, xn_render_png, xn_verify,
//! xn_compile_timeline, xn_apply_transaction, xn_last_changeset,
//! xn_serialize, xn_free_buf`. Every one of those (other than
//! `xn_get_library_info`) needs API-REQ-24's `XnHandle`
//! (`(slot, generation)` packed into a `u64`) and the slot registry
//! behind it (IDLE/BUSY/CANCEL_REQUESTED/POISONED/CLOSED states,
//! `begin_op`, generation-based use-after-close/ABA rejection) --- real,
//! substantial, still-unbuilt machinery (App L C.1/C.3's own ticket), not
//! a one-slice add. `xn_open_and_slide_count` is a smaller, honestly
//! narrower precursor instead: a single-call, handle-free operation that
//! opens a document blob and reports its slide count in one round trip,
//! needing none of the registry's persistent state to be real and useful
//! today. It will very likely be superseded (not merely joined) by the
//! real `xn_open`/`xn_slide_count` pair once the registry lands --- this
//! doc comment says so up front rather than implying otherwise.
//!
//! ARCH-REQ-16 shape rules, checked against the signature below: only
//! `#[repr(C)]`-safe POD (raw pointers, `usize`, `i32`) crosses the
//! boundary; no Rust enum with data does --- [`crate::XnCode`]/
//! [`xenon_core::error::XnError`] never appear in the signature, only
//! `XnCode`'s already-`i32` catalog code does (via [`crate::XnCode::
//! as_i32`]); the one buffer is a `(ptr, len)` pair, never a Rust
//! slice/`Vec` type crossing directly. The C header (`cbindgen` + a
//! checked-in golden diff, ARCH-REQ-16/17f) is out of scope for this run
//! --- no such generation step exists anywhere in this repository yet
//! (no `cbindgen.toml`, no header-golden CI job); that is honestly still
//! future work, not something this slice claims to close.

use crate::guard::call_guarded;
use crate::{Blob, Engine, XnCode, XnError};

/// Open a single in-memory `.pptx` document blob and report its slide
/// count in one call --- no persisted handle, no registry. Wired through
/// [`call_guarded`] (stage `"xn_open_and_slide_count"`) so a panic
/// anywhere beneath it, including one from a transitive dependency this
/// crate does not control, is contained into `E_INTERNAL` (99) instead of
/// unwinding across this real `extern "C"` frame.
///
/// Returns an [`XnCode`] `i32`: `0` (`XN_OK`) on success, with the real
/// slide count written to `*out_slide_count`. A nonzero catalog code
/// (`E_INVALID_ARG`, `E_NOT_OPC`, `E_MALFORMED_REQUIRED`, `E_ENCRYPTED`,
/// `E_RESOURCE`, or `E_INTERNAL` for a contained panic) means
/// `*out_slide_count` is left at `0`, never a stale or uninitialized
/// value from a previous call through the same pointer.
///
/// # Safety
/// - `doc_ptr` may be null only if `doc_len == 0`; otherwise it must
///   point to at least `doc_len` readable, initialized bytes, valid for
///   the duration of this call (App L C.3's `(ptr, len)` buffer
///   convention).
/// - `out_slide_count` must be non-null, valid for writes, and properly
///   aligned for `u32`. It is written unconditionally: zeroed first (App
///   L C.3's entry-point template, "zero out-buffers" step), then
///   overwritten with the real count on success.
/// - Neither pointer's referent may be concurrently mutated by another
///   thread while this call is in flight.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn xn_open_and_slide_count(
    doc_ptr: *const u8,
    doc_len: usize,
    out_slide_count: *mut u32,
) -> i32 {
    if out_slide_count.is_null() {
        return XnCode::InvalidArg.as_i32();
    }
    // SAFETY: the caller contract above guarantees `out_slide_count` is
    // non-null, writable, and properly aligned for a `u32`. Zeroed first
    // so every early-return error path below (including the one right
    // after this) leaves a defined value, never uninitialized memory or a
    // stale value from a prior call through the same pointer.
    unsafe {
        *out_slide_count = 0;
    }

    if doc_ptr.is_null() && doc_len != 0 {
        return XnCode::InvalidArg.as_i32();
    }

    // SAFETY: the caller contract above guarantees `doc_ptr` is either
    // null with `doc_len == 0` (the zero-length branch below, which never
    // dereferences it) or points to `doc_len` readable, initialized bytes
    // for the duration of this call.
    let bytes: &[u8] = unsafe {
        if doc_len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(doc_ptr, doc_len)
        }
    };

    let result: Result<u32, XnError> = call_guarded("xn_open_and_slide_count", || {
        let blobs = [Blob {
            name: "document",
            bytes,
        }];
        let engine = Engine::open(&blobs, "{}")?;
        Ok(engine.slide_count())
    });

    match result {
        Ok(count) => {
            // SAFETY: same non-null/writable/aligned contract as the
            // zeroing write above.
            unsafe {
                *out_slide_count = count;
            }
            XnCode::Ok.as_i32()
        }
        Err(e) => e.code(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, unsafe_code)]
mod tests {
    use super::*;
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

    /// Calls [`xn_open_and_slide_count`] through an explicit raw function
    /// pointer typed exactly as a genuine foreign caller (a linked C
    /// program, or a `dlopen`/`GetProcAddress`'d symbol) would see it ---
    /// not a bare Rust call expression --- so every test below genuinely
    /// goes through the compiled `extern "C"` entry via an indirect call,
    /// the same shape of call site a real cross-language caller would
    /// produce.
    unsafe fn call_through_raw_fn_pointer(
        doc_ptr: *const u8,
        doc_len: usize,
        out_slide_count: *mut u32,
    ) -> i32 {
        let f: unsafe extern "C" fn(*const u8, usize, *mut u32) -> i32 = xn_open_and_slide_count;
        // SAFETY: forwards this function's own identical safety contract
        // to the callee; every call site below upholds it.
        unsafe { f(doc_ptr, doc_len, out_slide_count) }
    }

    /// Real end-to-end proof: a real three-slide `.pptx` from
    /// `corpus/00_smoke/`, opened through the real ABI symbol (not
    /// `Engine::open` directly), reports the correct slide count.
    #[test]
    fn real_three_slide_fixture_reports_three_through_the_real_abi_symbol() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let mut out: u32 = 0;
        let code = unsafe { call_through_raw_fn_pointer(bytes.as_ptr(), bytes.len(), &mut out) };
        assert_eq!(code, XnCode::Ok.as_i32());
        assert_eq!(out, 3);
    }

    /// STRUCTURE/overwrite proof, real files: the very same `out` memory
    /// location is reused across two calls against two different real
    /// fixtures. A regression that only *writes-if-Ok* without properly
    /// overwriting a previous nonzero value (e.g. an `if out == 0` guard,
    /// or a copy-paste that reused the wrong local) would leave the
    /// second call's answer wrong; this test would catch that, unlike a
    /// test that only ever writes into a freshly-zeroed local once.
    #[test]
    fn reused_out_pointer_is_overwritten_not_left_stale_across_two_real_documents() {
        let three = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let one = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let mut out: u32 = 999; // sentinel distinct from every real value below

        let code_a = unsafe { call_through_raw_fn_pointer(three.as_ptr(), three.len(), &mut out) };
        assert_eq!(code_a, XnCode::Ok.as_i32());
        assert_eq!(
            out, 3,
            "first call must overwrite the 999 sentinel with the real count"
        );

        let code_b = unsafe { call_through_raw_fn_pointer(one.as_ptr(), one.len(), &mut out) };
        assert_eq!(code_b, XnCode::Ok.as_i32());
        assert_eq!(
            out, 1,
            "second call must overwrite the stale 3 left by the prior call, not leave it"
        );
    }

    /// Error-path overwrite proof: a previously-populated `out` value
    /// (777, distinct from every real slide count and from 0) must be
    /// zeroed on a genuine `E_INVALID_ARG` return, not left stale --- the
    /// "zero out-buffers" step of the App L C.3 entry-point template,
    /// exercised through the real ABI symbol.
    #[test]
    fn error_path_zeroes_a_previously_populated_out_pointer_instead_of_leaving_it_stale() {
        let mut out: u32 = 777; // sentinel: must not survive an error return
        let empty: [u8; 0] = [];
        let code = unsafe { call_through_raw_fn_pointer(empty.as_ptr(), 0, &mut out) };
        assert_eq!(code, XnCode::InvalidArg.as_i32());
        assert_eq!(
            out, 0,
            "an error return must zero the out-buffer, not leave the 777 sentinel"
        );
    }

    /// Null `out_slide_count` is rejected up front (`E_INVALID_ARG`)
    /// without ever dereferencing it --- if the null check were removed
    /// or misordered, this test would segfault the test process rather
    /// than observe a clean `Err`-shaped return, which is itself proof
    /// the check is load-bearing rather than decorative.
    #[test]
    fn null_out_pointer_is_rejected_without_dereferencing_it() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let code = unsafe {
            call_through_raw_fn_pointer(bytes.as_ptr(), bytes.len(), std::ptr::null_mut())
        };
        assert_eq!(code, XnCode::InvalidArg.as_i32());
    }

    /// SPEC-07's own edge-case list, through the real ABI symbol this
    /// time (not just `Engine::open` directly, `xenon-core`'s own test):
    /// the eight-byte CFB signature maps to `E_ENCRYPTED`.
    #[test]
    fn cfb_signature_maps_to_encrypted_through_the_real_abi_symbol() {
        let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        bytes.extend(std::iter::repeat_n(0u8, 504));
        let mut out: u32 = 0;
        let code = unsafe { call_through_raw_fn_pointer(bytes.as_ptr(), bytes.len(), &mut out) };
        assert_eq!(code, XnCode::Encrypted.as_i32());
        assert_eq!(out, 0);
    }

    /// Garbage, non-ZIP bytes map to `E_NOT_OPC`, through the real ABI
    /// symbol.
    #[test]
    fn garbage_bytes_map_to_not_opc_through_the_real_abi_symbol() {
        let bytes = b"this is not a zip file at all, just text".to_vec();
        let mut out: u32 = 0;
        let code = unsafe { call_through_raw_fn_pointer(bytes.as_ptr(), bytes.len(), &mut out) };
        assert_eq!(code, XnCode::NotOpc.as_i32());
        assert_eq!(out, 0);
    }

    /// A `#[cfg(test)]`-only companion `extern "C"` symbol. It is never
    /// compiled into a real build (no `cfg(test)` code ships in a release
    /// artifact or a future cdylib) --- its entire purpose is proving
    /// ARCH-REQ-12's `catch_unwind` containment holds at a genuine
    /// `extern "C"` frame, not just inside a plain Rust closure the way
    /// every `guard.rs` test already does. Real production code has no
    /// reachable panic to trigger on purpose (`unwrap_used`/`expect_used`
    /// are workspace-denied in engine crates, so `Engine::open` cannot be
    /// made to panic honestly on any real input) --- this synthetic panic
    /// is the same technique `guard.rs`'s own tests already use
    /// (`call_guarded_converts_a_panic_into_e_internal_instead_of_unwinding`),
    /// one real ABI frame further out.
    #[no_mangle]
    unsafe extern "C" fn xn_test_only_panic_probe(out: *mut u32) -> i32 {
        if !out.is_null() {
            // SAFETY: only dereferenced after the null check on this
            // exact pointer, immediately above.
            unsafe {
                *out = 0;
            }
        }
        let result: Result<u32, XnError> = call_guarded("xn_test_only_panic_probe", || {
            panic!("synthetic panic at a real extern \"C\" frame, ARCH-REQ-12 containment probe");
        });
        match result {
            Ok(_) => XnCode::Ok.as_i32(),
            Err(e) => e.code(),
        }
    }

    /// The core proof this module exists for: a panic raised beneath a
    /// genuine `extern "C"` frame (called through a raw function pointer,
    /// exactly like [`call_through_raw_fn_pointer`] above) is contained
    /// to `E_INTERNAL`, not left to unwind across that frame or abort the
    /// process. This is not a hypothetical hazard: sabotaging this slice
    /// (temporarily replacing the `call_guarded(...)` call above with a
    /// direct, unguarded call to the same panicking closure) was verified
    /// to make the *entire test process abort* --- `thread caused
    /// non-unwinding panic. aborting.`, exit code `STATUS_STACK_BUFFER_
    /// OVERRUN` on this toolchain/platform --- not merely fail one
    /// assertion or even one test. That is rustc's own runtime enforcement
    /// that an unwind may not cross a real `extern "C"` frame, observed
    /// directly rather than only cited from the language reference. The
    /// final section of this test re-calls the real production symbol
    /// afterward as direct proof the process is still alive and
    /// functioning normally post-containment --- with the guard removed,
    /// that call (and the rest of the suite) never runs at all.
    #[test]
    fn panic_inside_a_real_extern_c_frame_is_contained_to_e_internal_not_an_abort() {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {})); // silence stderr, same technique as guard.rs's tests

        let f: unsafe extern "C" fn(*mut u32) -> i32 = xn_test_only_panic_probe;
        let mut out: u32 = 123;
        let code = unsafe { f(&mut out) };

        std::panic::set_hook(prev);

        assert_eq!(
            code,
            XnCode::Internal.as_i32(),
            "a panic inside a real extern \"C\" frame must convert to E_INTERNAL, not abort/unwind past it"
        );
        assert_eq!(
            out, 0,
            "the probe zeroes its own out-pointer before panicking"
        );

        // Proof of life: the process survived the contained panic and
        // this crate's real ABI symbol still works correctly afterward.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let mut real_out: u32 = 0;
        let real_code =
            unsafe { call_through_raw_fn_pointer(bytes.as_ptr(), bytes.len(), &mut real_out) };
        assert_eq!(real_code, XnCode::Ok.as_i32());
        assert_eq!(real_out, 3);
    }
}
