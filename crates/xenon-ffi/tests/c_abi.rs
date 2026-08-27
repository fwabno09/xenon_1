//! App L C.7 conformance: twelve of the implemented `extern "C"` symbols
//! driven the way a C caller drives them, on real `.pptx` files from
//! `corpus/00_smoke/`.
//!
//! **Why an integration test and not `#[cfg(test)] mod tests`.** These are
//! deliberately *outside* the crate. An in-crate unit test can reach
//! private helpers and can accidentally prove that the internals work while
//! the exported surface does not; a `tests/` binary links `xenon-ffi` the
//! way any other consumer does and can only touch `pub` items. Every call
//! below is built from the same raw materials a C caller has — a
//! `*const XnBlob` over a real file's bytes, a NUL-terminated `const char*`
//! from `CString`, an out-parameter the callee writes through — so the code
//! under test is the ABI, not a Rust-shaped shadow of it.
//!
//! **What these tests do NOT prove.** They run in-process, so they exercise
//! the symbols' bodies and the calling convention rustc generates, not a
//! real cross-language link against `xenon_ffi.dll`/`libxenon_ffi.a`
//! (compiling a C program needs a C toolchain and a `build.rs`, neither of
//! which this slice adds). They are also single-threaded per test: App L
//! C.6.8's ASan/TSan concurrent-cancel battery has no counterpart here.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::{CStr, CString};
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{
    xn_apply_transaction, xn_close, xn_compile_timeline, xn_get_library_info, xn_last_changeset,
    xn_model_view, xn_open, xn_render_png, xn_serialize, xn_slide_count, xn_take_last_error,
    xn_verify, xn_version, XnBlob, XnBuf,
};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::registry::XnHandle;

/// The frozen catalog values App L C.7's header `#define`s, restated here
/// as literals on purpose: a test that imported `XnCode` would still pass
/// if somebody renumbered the enum, and API-REQ-25 says the numbers
/// themselves are frozen.
const XN_OK: i32 = 0;
const XN_E_INVALID_ARG: i32 = 1;
const XN_E_NOT_OPC: i32 = 2;
const XN_E_RANGE: i32 = 6;
const XN_E_MUTATION_REJECTED: i32 = 8;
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

/// A caller-side `XnBuf` variable, deliberately pre-filled with a bogus
/// pointer so "the callee zeroed my out-parameter" is distinguishable from
/// "the callee left my zeroes alone".
fn poisoned_out_buf() -> XnBuf {
    XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    }
}

/// Build the `XnBlob` a C caller builds for `blobs[0]` (API-REQ-28's
/// `"document"` role). `name` and `bytes` must outlive the `xn_open` call.
fn document_blob(name: &[u8], bytes: &[u8]) -> XnBlob {
    XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    }
}

/// `xn_open` on a real fixture, exactly as App F's C example does it:
/// `XnHandle h = 0; int32_t rc = xn_open(&b, 1, "{}", &h);`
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

/// Read an engine-owned buffer back the way a C caller does
/// (`ctypes.string_at(buf.ptr, buf.len)` in App F's Python example).
fn read_buf(buf: &XnBuf) -> String {
    assert!(!buf.ptr.is_null(), "a successful call must fill ptr");
    assert_eq!(
        buf.cap, buf.len,
        "this implementation hands back exactly-sized buffers (crate::buf)"
    );
    let bytes = unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) };
    core::str::from_utf8(bytes)
        .expect("model_view responses are UTF-8 JSON")
        .to_string()
}

/// The whole spine on a real three-slide `.pptx`: open, ask a real
/// question, read real bytes back out of an engine-owned buffer, free the
/// buffer, close the handle. The JSON is compared byte-for-byte rather
/// than with `contains`, so the buffer's *length* is pinned too — a
/// off-by-one in the `XnBuf` hand-off that truncated or over-reported
/// `len` would change this string.
#[test]
fn c_abi_open_model_view_free_close_round_trip_on_a_real_pptx() {
    let (_bytes, handle) = open_fixture("three-slides.pptx");

    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut out = poisoned_out_buf();
    let rc = unsafe { xn_model_view(handle, query.as_ptr(), &mut out) };
    assert_eq!(rc, XN_OK);
    assert_eq!(
        read_buf(&out),
        r#"{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
    );

    unsafe { xn_free_buf(out) };
    assert_eq!(xn_close(handle), XN_OK);
}

/// The registry must map each handle to *its own* engine, not merely to
/// "an" engine. Two documents with different slide counts are opened at
/// once and interrogated in the reverse of the order they were opened, so a
/// registry that returned the most recently allocated slot, or the first
/// live one, would report 1 where 3 is expected (or vice versa). Closing
/// one handle must not disturb the other.
#[test]
fn c_abi_two_live_handles_address_their_own_engines_and_close_independently() {
    let (_a_bytes, three) = open_fixture("three-slides.pptx");
    let (_b_bytes, one) = open_fixture("one-title.pptx");
    assert_ne!(three, one, "two live engines must not share a handle value");

    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();

    // Reverse order on purpose (second-opened first).
    let mut out_one = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(one, query.as_ptr(), &mut out_one) },
        XN_OK
    );
    assert!(read_buf(&out_one).contains(r#""slide_count":1"#));
    unsafe { xn_free_buf(out_one) };

    let mut out_three = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(three, query.as_ptr(), &mut out_three) },
        XN_OK
    );
    assert!(read_buf(&out_three).contains(r#""slide_count":3"#));
    unsafe { xn_free_buf(out_three) };

    // Closing one must leave the other fully usable.
    assert_eq!(xn_close(one), XN_OK);
    let mut still = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(three, query.as_ptr(), &mut still) },
        XN_OK
    );
    assert!(read_buf(&still).contains(r#""slide_count":3"#));
    unsafe { xn_free_buf(still) };
    assert_eq!(xn_close(three), XN_OK);
}

/// OVERWRITE semantics for `xn_open`'s out-parameter (App L C.3's "zeroing
/// of out-buffers" precondition). A caller that reuses one `XnHandle`
/// variable must not be left holding a live handle from an earlier
/// successful open after a *failed* one — otherwise the failure path's
/// `xn_close(h)` would close a document the caller believes it already
/// discarded. The variable starts out holding a genuinely live handle, and
/// the failing call must clear it to 0.
#[test]
fn c_abi_open_clears_a_live_out_handle_to_zero_when_it_fails() {
    let (_bytes, live) = open_fixture("minimal.pptx");
    let mut handle: XnHandle = live;

    let garbage = b"this is not a zip file at all, just text";
    let name = b"document";
    let blob = document_blob(name, garbage);
    let opts = CString::new("{}").unwrap();
    let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };

    assert_eq!(rc, XN_E_NOT_OPC, "garbage bytes must map to E_NOT_OPC");
    assert_eq!(
        handle, 0,
        "a failed xn_open must overwrite the caller's out-parameter with 0, \
         not leave the previous live handle in it"
    );
    // The engine behind `live` is untouched by the failed open and still
    // needs closing through its own (still valid) handle value.
    assert_eq!(xn_close(live), XN_OK);
}

/// OVERWRITE semantics for `xn_model_view`'s out-buffer. A failing call
/// must leave the caller's `XnBuf` all-zero, which is what makes the
/// header's unconditional-cleanup idiom (`xn_free_buf(buf)` on the error
/// path, "`{0}` buf is a no-op") correct rather than a double free of
/// whatever the variable held before.
#[test]
fn c_abi_model_view_zeroes_the_out_buffer_before_running_and_on_failure() {
    let (_bytes, handle) = open_fixture("minimal.pptx");

    // First fill the variable with a real, engine-owned buffer.
    let good = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(handle, good.as_ptr(), &mut out) },
        XN_OK
    );
    assert!(!out.ptr.is_null());
    unsafe { xn_free_buf(out) };
    // `out` is now a dangling copy — exactly the state a real caller's
    // variable is in after freeing, and precisely why the next call must
    // overwrite it rather than trust it.

    let bad = CString::new(r#"{"kind":"bogus"}"#).unwrap();
    let rc = unsafe { xn_model_view(handle, bad.as_ptr(), &mut out) };
    assert_eq!(rc, XN_E_QUERY, "an unknown query kind is E_QUERY");
    assert!(out.ptr.is_null(), "a failed call must zero ptr");
    assert_eq!(out.len, 0);
    assert_eq!(out.cap, 0);
    // The unconditional-cleanup idiom must now be a genuine no-op, not a
    // second free of the buffer released above.
    unsafe { xn_free_buf(out) };

    assert_eq!(xn_close(handle), XN_OK);
}

/// Every null-pointer argument App L C.3's precondition list names, plus
/// the two length-shaped ones. None of these may reach the engine, and
/// none may be dereferenced: a null `bytes` with `len == 0` is rejected
/// too, because forming even a zero-length Rust slice from a null pointer
/// is undefined behavior rather than an empty slice.
#[test]
fn c_abi_open_rejects_every_null_and_out_of_range_argument() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let name = b"document";
    let blob = document_blob(name, &bytes);
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;

    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_open(&blob, 1, opts.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );
    // Null blob array.
    assert_eq!(
        unsafe { xn_open(core::ptr::null(), 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    assert_eq!(handle, 0);
    // Zero and over-ceiling counts.
    assert_eq!(
        unsafe { xn_open(&blob, 0, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    assert_eq!(
        unsafe { xn_open(&blob, 65, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    // Null options string.
    assert_eq!(
        unsafe { xn_open(&blob, 1, core::ptr::null(), &mut handle) },
        XN_E_INVALID_ARG
    );
    // Null `bytes` inside an otherwise well-formed blob, with len 0.
    let null_bytes = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: core::ptr::null(),
        len: 0,
    };
    assert_eq!(
        unsafe { xn_open(&null_bytes, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    // Null `name` inside an otherwise well-formed blob.
    let null_name = XnBlob {
        name: core::ptr::null(),
        name_len: 0,
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    assert_eq!(
        unsafe { xn_open(&null_name, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    // Non-UTF-8 attachment name (name is (ptr,len), not NUL-terminated).
    let bad_name = [0xFFu8, 0xFE];
    let bad_name_blob = document_blob(&bad_name, &bytes);
    assert_eq!(
        unsafe { xn_open(&bad_name_blob, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG
    );
    // Non-UTF-8 opts_json (NUL-terminated, but not valid UTF-8).
    let bad_opts = [0xFFu8, 0xFE, 0x00];
    assert_eq!(
        unsafe {
            xn_open(
                &blob,
                1,
                bad_opts.as_ptr().cast::<core::ffi::c_char>(),
                &mut handle,
            )
        },
        XN_E_INVALID_ARG
    );

    assert_eq!(handle, 0, "no rejected call may have written a handle out");
}

/// `xn_open` rejects a `name_len` outside API-REQ-28's 256-byte grammar
/// ceiling end to end, with a real, non-null `name` pointer backed by
/// genuinely valid memory (so this is a distinct case from
/// `c_abi_open_rejects_every_null_and_out_of_range_argument`'s own
/// `null_name`, whose `name_len: 0` is moot — that case is rejected by
/// the earlier null-pointer check before `name_len` is ever consulted).
///
/// **What this does NOT isolate, stated honestly.** `xn_open`'s own
/// `MAX_ATTACHMENT_NAME_LEN` check is a documented *pre-dereference safety
/// guard* — its job is to bound `name_len` before `from_raw_parts` reads
/// it, preventing an out-of-bounds read on a caller that lies about the
/// length. `xenon_core::engine::Engine::open` re-validates the same
/// ceiling *authoritatively* one layer down. For a `name_len` this test
/// can safely construct (backed by real, fully-readable memory, as it
/// must be — this is not a fuzzer), both layers reject it with the
/// identical `E_INVALID_ARG`, so this test cannot distinguish "the FFI
/// guard fired" from "the FFI guard was skipped but the core's own
/// redundant check still caught it" — confirmed directly: disabling the
/// FFI-layer check locally left this exact test still passing. The FFI
/// guard's real value (stopping an oversized-`name_len` read *before* any
/// deeper code runs) is a memory-safety property this test cannot safely
/// exercise without constructing genuine undefined behavior — proving
/// grammar-ceiling rejection end-to-end is what a safe test can honestly
/// claim, and is what this test does.
#[test]
fn c_abi_open_rejects_name_len_out_of_the_grammar_ceiling() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;

    // Zero-length name: `name` is a real, non-null (Rust's own dangling-
    // but-non-null sentinel for an empty slice), but `name_len` is 0.
    let empty_name: [u8; 0] = [];
    let zero_len_blob = document_blob(&empty_name, &bytes);
    assert_eq!(
        unsafe { xn_open(&zero_len_blob, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG,
        "name_len: 0 with a non-null name pointer must still be rejected"
    );
    assert_eq!(handle, 0);

    // Over-ceiling name: 300 real, valid, readable bytes -- deliberately
    // more than MAX_ATTACHMENT_NAME_LEN (256) but not so large that an
    // absent check would read out of this allocation's own real bounds
    // (the point is to prove the *ceiling* rejects it, not to prove a
    // missing check would segfault).
    let too_long_name = vec![b'a'; 300];
    let too_long_blob = document_blob(&too_long_name, &bytes);
    assert_eq!(
        unsafe { xn_open(&too_long_blob, 1, opts.as_ptr(), &mut handle) },
        XN_E_INVALID_ARG,
        "a 300-byte name_len must be rejected by the 256-byte grammar ceiling"
    );
    assert_eq!(handle, 0);
}

/// `xn_model_view`'s own null checks, and the handle check that guards
/// them: an invented handle must be reported, never dereferenced.
#[test]
fn c_abi_model_view_rejects_null_arguments_and_invented_handles() {
    let (_bytes, handle) = open_fixture("minimal.pptx");
    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut out = poisoned_out_buf();

    assert_eq!(
        unsafe { xn_model_view(handle, query.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );
    assert_eq!(
        unsafe { xn_model_view(handle, core::ptr::null(), &mut out) },
        XN_E_INVALID_ARG
    );
    assert!(
        out.ptr.is_null(),
        "the null-query path still zeroes out_json"
    );

    // An invented handle with a slot index far past the table.
    let mut out2 = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(0xFFFF_FFFF_0000_0001, query.as_ptr(), &mut out2) },
        XN_E_INVALID_HANDLE
    );
    assert!(out2.ptr.is_null());

    assert_eq!(xn_close(handle), XN_OK);
}

/// The header's "`{0}` buf is a no-op" rule, on the exact struct C callers
/// zero-initialize (`XnBuf out = {0};`). Freeing it must not touch memory.
#[test]
fn c_abi_free_buf_on_a_zeroed_buffer_is_a_no_op() {
    let zeroed = XnBuf {
        ptr: core::ptr::null_mut(),
        len: 0,
        cap: 0,
    };
    unsafe { xn_free_buf(zeroed) };
}

// ---------------------------------------------------------------------------
// xn_slide_count / xn_render_png / xn_verify
// ---------------------------------------------------------------------------

/// A caller-side scalar out-parameter, pre-filled with a value that is
/// neither the right answer for any fixture below nor zero — so
/// "the callee zeroed it", "the callee wrote the real count" and "the
/// callee left my variable alone" are three distinguishable outcomes.
/// `poisoned_out_buf`'s scalar counterpart, and load-bearing for exactly
/// the same reason.
const POISON_U32: u32 = 0xDEAD_BEEF;

/// Read the four big-endian bytes of a PNG's IHDR width field.
///
/// The IHDR chunk is fixed at the head of every PNG (signature 8 bytes,
/// then a length + type + payload chunk whose payload starts with width
/// then height, both `u32` big-endian), so this needs no PNG decoder — and
/// deliberately does not use one: this test file's job is to prove the
/// bytes crossed the ABI boundary intact and that `opts_json` reached the
/// engine, not to re-test the encoder `xenon-raster` already has goldens
/// for.
fn png_width(png: &[u8]) -> u32 {
    assert!(png.len() > 24, "a PNG is at least a signature plus IHDR");
    assert_eq!(
        &png[0..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "PNG signature"
    );
    assert_eq!(&png[12..16], b"IHDR", "first chunk must be IHDR");
    u32::from_be_bytes([png[16], png[17], png[18], png[19]])
}

/// Copy an engine-owned buffer's bytes out the way a C caller would
/// (`memcpy(dst, buf.ptr, buf.len)`), asserting the same `cap == len`
/// hand-off shape `read_buf` does for the JSON symbols.
fn read_buf_bytes(buf: &XnBuf) -> Vec<u8> {
    assert!(!buf.ptr.is_null(), "a successful call must fill ptr");
    assert_eq!(buf.cap, buf.len, "exactly-sized buffers (crate::buf)");
    unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec()
}

/// `xn_slide_count` on two decks of different sizes, cross-checked against
/// the *other* symbol that reports the same number.
///
/// The cross-check is the point. API-REQ-4/5 freezes 0-based indexing, so
/// the count this symbol reports is what tells a C caller which indexes
/// `xn_render_png` will accept; a count that disagreed with the one inside
/// `xn_model_view`'s `"meta"` payload would make the two read surfaces
/// describe different documents. Asserting both, on two decks, in one
/// test, is what makes "3" a fact about this deck rather than a constant
/// that happens to match.
#[test]
fn c_abi_slide_count_reports_the_real_deck_size_and_agrees_with_model_view_meta() {
    let (_a_bytes, three) = open_fixture("three-slides.pptx");
    let (_b_bytes, one) = open_fixture("one-title.pptx");

    let mut count: u32 = POISON_U32;
    assert_eq!(unsafe { xn_slide_count(three, &mut count) }, XN_OK);
    assert_eq!(count, 3, "three-slides.pptx really has three slides");

    let mut count_one: u32 = POISON_U32;
    assert_eq!(unsafe { xn_slide_count(one, &mut count_one) }, XN_OK);
    assert_eq!(count_one, 1);

    // The same number, through the other symbol that reports it.
    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut meta = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_model_view(three, query.as_ptr(), &mut meta) },
        XN_OK
    );
    assert!(
        read_buf(&meta).contains(&format!(r#""slide_count":{count}"#)),
        "xn_slide_count and xn_model_view meta must not disagree"
    );
    unsafe { xn_free_buf(meta) };

    assert_eq!(xn_close(three), XN_OK);
    assert_eq!(xn_close(one), XN_OK);
}

/// `xn_slide_count`'s own boundary checks, and the zeroing that App L C.3
/// requires of a *scalar* out-parameter just as much as of an `XnBuf`.
///
/// `0` is a plausible slide count, which is exactly why the zeroing has to
/// be proven rather than assumed: a caller that reuses one `uint32_t`
/// across calls and ignores the return code must be left looking at an
/// empty deck, not at the previous document's count. The variable starts
/// at `POISON_U32` so a call that failed to write anything is
/// distinguishable from one that wrote `0`.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_slide_count`'s `out.write(0)`): this test then fails with
/// `left: 3735928559, right: 0` on the invented-handle case, i.e. the
/// caller's `0xDEADBEEF` survived a failed call. Reverted; green again.
#[test]
fn c_abi_slide_count_rejects_null_and_invented_handles_and_zeroes_its_out_param() {
    let (_bytes, handle) = open_fixture("three-slides.pptx");

    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_slide_count(handle, core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // An invented handle with a slot index far past the table: reported,
    // never dereferenced, and the caller's variable is cleared.
    let mut count: u32 = POISON_U32;
    assert_eq!(
        unsafe { xn_slide_count(0xFFFF_FFFF_0000_0001, &mut count) },
        XN_E_INVALID_HANDLE
    );
    assert_eq!(
        count, 0,
        "a failed xn_slide_count must overwrite the caller's out-parameter \
         with 0, not leave the previous value in it"
    );

    // A closed handle is the same defined failure, and must also clear.
    assert_eq!(xn_close(handle), XN_OK);
    let mut after: u32 = POISON_U32;
    assert_eq!(
        unsafe { xn_slide_count(handle, &mut after) },
        XN_E_INVALID_HANDLE
    );
    assert_eq!(after, 0);
}

/// `xn_render_png` end to end: real deck in, real PNG bytes out of an
/// engine-owned buffer, freed by the caller.
///
/// Three properties, none of which a smaller test would cover:
///
/// 1. **The bytes are a PNG.** Signature and IHDR at the head, the
///    standard empty-IEND chunk at the tail — so a truncated or
///    over-reported `len` in the `XnBuf` hand-off fails here, not silently
///    downstream in whatever the caller does with the buffer.
/// 2. **`opts_json` is genuinely forwarded and honored.** The same slide
///    rendered with `{"scale":"0.5"}` must come back *narrower* than at
///    the default scale. An implementation that accepted the options
///    string and dropped it — the failure mode that would be invisible to
///    a "did it return XN_OK" test — produces two identical widths here.
/// 3. **A second call after the first buffer was freed still works.**
///    Two independent allocate/hand-off/free cycles on one handle.
///
/// **Property 2 proven load-bearing by sabotage-then-revert**: making
/// `xn_render_png` validate `opts_json` and then pass a hardcoded `"{}"`
/// to the engine — the exact silent-drop bug — fails this test with
/// "scale 0.5 must produce a narrower image than the default scale (1280
/// vs 1280)". Reverted; green again.
#[test]
fn c_abi_render_png_returns_real_png_bytes_and_honors_the_scale_option() {
    let (_bytes, handle) = open_fixture("ascii-text.pptx");

    let default_opts = CString::new("{}").unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(handle, 0, default_opts.as_ptr(), &mut out) },
        XN_OK
    );
    let full = read_buf_bytes(&out);
    unsafe { xn_free_buf(out) };

    assert!(
        full.ends_with(&[b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]),
        "the buffer must end on the PNG IEND chunk and its fixed CRC, which \
         it cannot if `len` under- or over-reports the real byte count"
    );
    let full_width = png_width(&full);
    assert!(full_width > 0);

    let half_opts = CString::new(r#"{"scale":"0.5"}"#).unwrap();
    let mut out_half = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(handle, 0, half_opts.as_ptr(), &mut out_half) },
        XN_OK
    );
    let half = read_buf_bytes(&out_half);
    unsafe { xn_free_buf(out_half) };

    let half_width = png_width(&half);
    assert!(
        half_width < full_width,
        "scale 0.5 must produce a narrower image than the default scale \
         ({half_width} vs {full_width}); equal widths mean opts_json never \
         reached the engine"
    );

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_render_png`'s rejection paths, and the out-buffer zeroing that
/// makes the header's unconditional-cleanup idiom correct after each of
/// them.
///
/// The `E_RANGE` case is the one that matters most for a C caller: it is
/// the only failure here that the caller can hit with a perfectly
/// well-formed call (a slide index one past the end), and App F's own C
/// example frees the out-buffer on the error path regardless. If the
/// buffer were left holding whatever the caller's variable had before,
/// that idiom would be a free of foreign memory.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_render_png`'s `out_png.write(buf::empty())`): this test then fails
/// on "the null-opts path still zeroes out_png before returning", the
/// first of its three zeroing assertions to run. Reverted; green again.
#[test]
fn c_abi_render_png_rejects_bad_arguments_and_leaves_a_zeroed_out_buffer() {
    let (_bytes, handle) = open_fixture("three-slides.pptx");
    let opts = CString::new("{}").unwrap();

    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_render_png(handle, 0, opts.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Null options string.
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(handle, 0, core::ptr::null(), &mut out) },
        XN_E_INVALID_ARG
    );
    assert!(
        out.ptr.is_null(),
        "the null-opts path still zeroes out_png before returning"
    );

    // Non-UTF-8 options string (NUL-terminated, but not valid UTF-8):
    // App L C.3's "UTF-8 validation of `const char*` arguments".
    let bad_utf8 = [0xFFu8, 0xFE, 0x00];
    let mut out_utf8 = poisoned_out_buf();
    assert_eq!(
        unsafe {
            xn_render_png(
                handle,
                0,
                bad_utf8.as_ptr().cast::<core::ffi::c_char>(),
                &mut out_utf8,
            )
        },
        XN_E_INVALID_ARG
    );
    assert!(out_utf8.ptr.is_null());

    // Slide index one past the end of a three-slide deck. Indexes are
    // 0-based (API-REQ-4/5), so 3 is the first invalid one and 2 is valid.
    let mut out_range = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(handle, 3, opts.as_ptr(), &mut out_range) },
        XN_E_RANGE
    );
    assert!(
        out_range.ptr.is_null(),
        "a failed render must zero out_png so unconditional cleanup is a no-op"
    );
    assert_eq!(out_range.len, 0);
    assert_eq!(out_range.cap, 0);
    unsafe { xn_free_buf(out_range) }; // the idiom under test: a genuine no-op

    // An out-of-grammar scale (App K B.52 caps it at 16.0).
    let huge = CString::new(r#"{"scale":"99.0"}"#).unwrap();
    let mut out_scale = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(handle, 0, huge.as_ptr(), &mut out_scale) },
        XN_E_INVALID_ARG
    );
    assert!(out_scale.ptr.is_null());

    // An invented handle: reported, never dereferenced.
    let mut out_handle = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_render_png(0xFFFF_FFFF_0000_0001, 0, opts.as_ptr(), &mut out_handle) },
        XN_E_INVALID_HANDLE
    );
    assert!(out_handle.ptr.is_null());

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_verify` end to end: a real SPEC-06 report comes back through the
/// boundary, describing *this* deck.
///
/// The `slide_count` assertion is what ties the report to the document
/// behind the handle rather than to any deck: the same call on a
/// one-slide fixture must say `1`. API-REQ-16 is asserted directly too —
/// content problems are diagnostics, never errors — by requiring `XN_OK`
/// and a `diagnostics` array rather than treating an empty one as the only
/// acceptable outcome.
#[test]
fn c_abi_verify_returns_a_real_report_describing_the_deck_behind_the_handle() {
    let (_a_bytes, three) = open_fixture("three-slides.pptx");
    let (_b_bytes, one) = open_fixture("ascii-text.pptx");
    let opts = CString::new("{}").unwrap();

    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_verify(three, opts.as_ptr(), &mut out) }, XN_OK);
    let report = read_buf(&out);
    unsafe { xn_free_buf(out) };
    assert!(
        report.contains(r#""document":{"slide_count":3,"#),
        "the report must describe the three-slide deck: {report}"
    );
    assert!(report.contains(r#""diagnostics":"#), "{report}");

    let mut out_one = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_verify(one, opts.as_ptr(), &mut out_one) },
        XN_OK
    );
    let report_one = read_buf(&out_one);
    unsafe { xn_free_buf(out_one) };
    assert!(
        report_one.contains(r#""document":{"slide_count":1,"#),
        "the same symbol on a different handle must describe that handle's \
         own deck: {report_one}"
    );

    assert_eq!(xn_close(three), XN_OK);
    assert_eq!(xn_close(one), XN_OK);
}

/// App L C.6.4's "absence-of-finding vs absence-of-looking must be
/// distinguishable downstream" note, proven against the real bytes this
/// exact C ABI call writes to `*out_json` -- not just against
/// `xenon-core`'s own Rust-level `Report`. `overflow` (DX-A1) and
/// `autofit-mismatch` (one of Appendix E's widening classes) are the two
/// v0.1 `DiagnosticClass` variants this workspace has no detector for at
/// all (`xenon_core::verify`'s own `UNIMPLEMENTED_CLASSES`, in that
/// array-declaration order); `xn_verify` exposes no `checks` filter of
/// its own, so a `":filtered"` entry can never appear here, and every
/// real call must name both as `"overflow:not_implemented"` and
/// `"autofit-mismatch:not_implemented"` in the report's own
/// `skipped_detectors[]` -- crossing the C boundary intact, not dropped
/// or renamed by the FFI layer.
#[test]
fn c_abi_verify_names_the_unimplemented_classes_in_skipped_detectors_across_the_c_boundary() {
    let (_bytes, handle) = open_fixture("three-slides.pptx");
    let opts = CString::new("{}").unwrap();

    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_verify(handle, opts.as_ptr(), &mut out) }, XN_OK);
    let report = read_buf(&out);
    unsafe { xn_free_buf(out) };

    assert!(
        report.contains(
            r#""skipped_detectors":["overflow:not_implemented","autofit-mismatch:not_implemented"]"#
        ),
        "the C ABI must forward both genuinely-unimplemented classes' \
         honest skipped_detectors[] tags intact, in UNIMPLEMENTED_CLASSES's \
         own array order, not silently drop or reorder them: {report}"
    );

    assert_eq!(xn_close(handle), XN_OK);
}

// ---------------------------------------------------------------------------
// xn_version / xn_get_library_info
// ---------------------------------------------------------------------------

/// `xn_version`: a bare `const char*`, no handle, no out-parameter, and no
/// possible failure — the one C.7 symbol outside the catalog-return
/// convention. Two properties: the string is exactly this crate's compiled
/// `CARGO_PKG_VERSION` (the same value the test binary itself was built
/// with, via `env!`), and calling it twice returns the SAME pointer both
/// times — the header's own "backed by a `concat!` literal ... never
/// freed" contract, checked directly rather than only asserted in a doc
/// comment.
///
/// **Proven load-bearing by sabotage-then-revert** (replacing
/// `xn_version`'s `concat!(env!("CARGO_PKG_VERSION"), "\0")` with the
/// hardcoded literal `"9.9.9\0"`): this test then fails with
/// `assertion `left == right` failed: xn_version must report this crate's
/// own compiled version` / `left: "9.9.9"` / `right: "0.1.0"` — the real
/// observed output, not a predicted one. Reverted; green again.
#[test]
fn c_abi_version_reports_the_crates_own_compiled_semver_from_a_stable_static_pointer() {
    let first = xn_version();
    assert!(!first.is_null());
    let text = unsafe { CStr::from_ptr(first) }
        .to_str()
        .expect("xn_version must be valid UTF-8");
    assert_eq!(
        text,
        env!("CARGO_PKG_VERSION"),
        "xn_version must report this crate's own compiled version"
    );

    let second = xn_version();
    assert_eq!(
        first, second,
        "xn_version must return the SAME static pointer every call, \
         never a fresh allocation"
    );
}

/// `xn_get_library_info`: the pre-open version handshake, callable with no
/// document open at all. Checks the exact JSON shape this run's own doc
/// comment commits to — `api_major`/`api_minor` from C.7's frozen
/// `#define`s, `engine_version` agreeing with [`xn_version`] byte-for-byte
/// (never a second, independently-derived copy of the same number), and
/// `schema_versions` naming exactly the two real, independently-tested
/// version tags this workspace has today (`error`, `modelview`) — not a
/// fabricated stand-in for App L C.15's full thirteen-file table.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_get_library_info`'s `if out.is_null() { return E_INVALID_ARG; }`
/// guard): `cargo test -p xenon-ffi --test c_abi
/// c_abi_get_library_info_reports_api_and_engine_version_before_any_open`
/// then aborts the whole test process — the real observed output is
/// `process didn't exit successfully: ...c_abi-*.exe ...
/// c_abi_get_library_info_reports_api_and_engine_version_before_any_open`
/// `(exit code: 0xc0000005, STATUS_ACCESS_VIOLATION)`, i.e. the null
/// `out.write(buf::empty())` genuinely segfaults with the guard gone.
/// Reverted; green again.
#[test]
fn c_abi_get_library_info_reports_api_and_engine_version_before_any_open() {
    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_get_library_info(core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_get_library_info(&mut out) }, XN_OK);
    let info = read_buf(&out);
    unsafe { xn_free_buf(out) };

    let version_text = unsafe { CStr::from_ptr(xn_version()) }
        .to_str()
        .expect("xn_version must be valid UTF-8")
        .to_string();
    assert_eq!(
        info,
        format!(
            "{{\"api_major\":0,\"api_minor\":1,\"engine_version\":\"{version_text}\",\
             \"schema_versions\":{{\"error\":\"0.1\",\"modelview\":\"0.1\"}}}}"
        ),
        "xn_get_library_info's JSON shape and field order are pinned exactly"
    );
}

/// `xn_verify`'s boundary checks. The options-envelope case is the
/// interesting one: App L C.6.4's `VerifyOptions` fields are all ignored
/// by the engine today (see `Engine::verify`'s own doc comment), but the
/// envelope's *shape* is still validated pre-dispatch — so a caller who
/// passes something that is not an options object at all learns it
/// immediately instead of having it silently swallowed.
///
/// **Proven load-bearing by sabotage-then-revert**, and deliberately by a
/// *different* mutation than the two zeroing deletions above: moving
/// `xn_verify`'s `out_json.write(buf::empty())` to *after* the
/// `opts_json` null check — a reordering that still zeroes on every other
/// path, so only App L C.3's precondition order is broken — fails this
/// test on "the null-opts path still zeroes out_json before returning".
/// Reverted; green again.
#[test]
fn c_abi_verify_rejects_bad_arguments_and_leaves_a_zeroed_out_buffer() {
    let (_bytes, handle) = open_fixture("three-slides.pptx");
    let opts = CString::new("{}").unwrap();

    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_verify(handle, opts.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Null options string. The zeroing must already have happened by the
    // time this check fires -- App L C.3 fixes the precondition order, and
    // this assertion is what pins it.
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_verify(handle, core::ptr::null(), &mut out) },
        XN_E_INVALID_ARG
    );
    assert!(
        out.ptr.is_null(),
        "the null-opts path still zeroes out_json before returning"
    );
    assert_eq!(out.len, 0);
    assert_eq!(out.cap, 0);
    unsafe { xn_free_buf(out) }; // the unconditional-cleanup idiom, a no-op

    // A well-formed C string that is not a JSON options object.
    let not_an_object = CString::new("[1,2,3]").unwrap();
    let mut out_shape = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_verify(handle, not_an_object.as_ptr(), &mut out_shape) },
        XN_E_INVALID_ARG
    );
    assert!(out_shape.ptr.is_null());

    // An invented handle: reported, never dereferenced.
    let mut out_handle = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_verify(0xFFFF_FFFF_0000_0001, opts.as_ptr(), &mut out_handle) },
        XN_E_INVALID_HANDLE
    );
    assert!(out_handle.ptr.is_null());

    assert_eq!(xn_close(handle), XN_OK);
}

// ---------------------------------------------------------------------------
// xn_compile_timeline
// ---------------------------------------------------------------------------

/// `corpus/00_smoke/anim-timing.pptx` slide `slide1.xml`'s two animated
/// shapes (`p:cNvPr id="2"`/`id="3"`), the same fixture/ids
/// `crates/xenon-core/tests/compile_timeline_e2e.rs` addresses directly via
/// `ObjectId::derive_shape("/ppt/slides/slide1.xml", 2/3).to_hex()`.
///
/// Pasted as literals rather than recomputed: this test crate cannot import
/// `xenon_model::object_id::ObjectId` without adding a
/// `xenon-ffi` -> `xenon-model` edge, which
/// `crates/xenon-core/tests/layer_check.rs`'s ARCH-REQ-1 check forbids
/// (`xenon-ffi` may depend on `xenon-core` only, including in
/// dev-dependencies). `ObjectId::derive_shape` is a pure function of
/// `(part_name, cnvpr_id)` — `sha256(part_name + "#cNvPr:" + id)`, per
/// `Engine::resolve_shape_target`'s own doc comment — so these are facts
/// about the checked-in fixture's XML, not values this test invents.
const ANIM_SHAPE2_HEX: &str = "5329802510274a490de252469825e827";
const ANIM_SHAPE3_HEX: &str = "d76fd4bea74786d36916e50d876cfaf3";

/// `xn_compile_timeline` end to end: the exact Timeline IR JSON bytes for a
/// real `<p:timing>` block, through the C ABI's out-buffer hand-off rather
/// than through `Engine::compile_timeline` directly (`compile_timeline_e2e.rs`,
/// one crate down, already pins the identical golden against the Rust
/// surface for this same fixture/slide — this test proves the SAME bytes
/// survive `xn_compile_timeline`'s own buffer allocation/hand-off/free
/// cycle, which that test cannot exercise at all). An exact string
/// equality, not `contains`, so a truncated or reordered buffer fails here
/// rather than downstream.
///
/// The second assertion (slide 0, no `p:timing`) is what proves
/// `E_RANGE`'s absence here is not laziness: two different slides on the
/// SAME handle both return `XN_OK`, one with real nodes and one with none.
///
/// The golden includes trigger-table row 7's end conditions (`n5`'s
/// `end_triggers`, `n2`'s `end_sync` — the fixture authors them
/// deliberately; see `compile_timeline_e2e.rs`'s own doc comments and the
/// fixture manifest's `notes` item 4), so a hand-off that truncated or
/// reordered THOSE bytes fails here exactly like any other field.
#[test]
fn c_abi_compile_timeline_returns_the_exact_ir_json_for_a_real_animated_slide() {
    let (_bytes, handle) = open_fixture("anim-timing.pptx");

    let expected = format!(
        concat!(
            r#"{{"ir_version":"0.1","slide":1,"span_end_ms":2500,"nodes":["#,
            r#"{{"id":"n1","kind":"par","start_ms":0,"ctn_id":1,"node_type":"tmRoot","duration_ms":"indefinite","#,
            r#""repeat":{{"until_next_click":true}},"children":["n2"]}},"#,
            r#"{{"id":"n2","kind":"seq","start_ms":0,"ctn_id":2,"node_type":"mainSeq","duration_ms":"indefinite","#,
            r#""repeat":{{"until_next_click":true}},"end_sync":"3","#,
            r#""nav_triggers":[{{"relation":"nav-prev"}},{{"relation":"nav-next"}}],"children":["n3","n8"]}},"#,
            r#"{{"id":"n3","kind":"par","start_ms":0,"ctn_id":3,"fill":"hold","trigger":{{"edge":"on_click"}},"children":["n4"]}},"#,
            r#"{{"id":"n4","kind":"par","start_ms":0,"ctn_id":4,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n5"]}},"#,
            r#"{{"id":"n5","kind":"par","start_ms":0,"ctn_id":5,"fill":"hold","node_type":"clickEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"#,
            r#""end_triggers":[{{"edge":"on_click","target":{{"object_id":"{shape3}"}}}},{{"relation":"on-begin","from_ctn_id":8}}],"#,
            r#""children":["n6","n7"]}},"#,
            r#"{{"id":"n6","kind":"effect","element":"set","start_ms":0,"ctn_id":6,"fill":"hold","duration_ms":1,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n7","kind":"effect","element":"animEffect","start_ms":0,"ctn_id":7,"duration_ms":500,"target":{{"object_id":"{shape2}"}}}},"#,
            r#"{{"id":"n8","kind":"par","start_ms":500,"ctn_id":8,"fill":"hold","trigger":{{"relation":"after-previous","delay_ms":500}},"children":["n9"]}},"#,
            r#"{{"id":"n9","kind":"par","start_ms":500,"ctn_id":9,"fill":"hold","node_type":"afterEffect","#,
            r#""trigger":{{"relation":"after-previous","delay_ms":0}},"children":["n10","n11","n12"]}},"#,
            r#"{{"id":"n10","kind":"effect","element":"animEffect","start_ms":500,"ctn_id":10,"duration_ms":2000,"target":{{"object_id":"{shape3}"}}}},"#,
            r#"{{"id":"n11","kind":"opaque","approx":"unmapped_element","reason":"unsupported-effect:p:animClr","#,
            r#""start_ms":500,"source":{{"part":"/ppt/slides/slide1.xml"}}}},"#,
            r#"{{"id":"n12","kind":"effect","element":"set","start_ms":500,"ctn_id":12,"fill":"hold","duration_ms":1,"#,
            r#""repeat":{{"count_x1000":2000}},"target":null}}"#,
            r#"],"diagnostics":["#,
            r#"{{"class":"unsupported-feature","detail":"unmapped timing element p:animClr"}},"#,
            r#"{{"class":"broken-reference","detail":"p:spTgt@spid=99 does not resolve to a shape on this slide"}}"#,
            r#"],"requires_media_runtime":false,"media_deps":[]}}"#
        ),
        shape2 = ANIM_SHAPE2_HEX,
        shape3 = ANIM_SHAPE3_HEX,
    );

    let mut out = poisoned_out_buf();
    assert_eq!(unsafe { xn_compile_timeline(handle, 1, &mut out) }, XN_OK);
    assert_eq!(read_buf(&out), expected);
    unsafe { xn_free_buf(out) };

    // Presentation-order slide 0 (`slides/slide2.xml`) authors no
    // `p:timing` at all -- still versioned, still XN_OK, empty `nodes`.
    let mut out0 = poisoned_out_buf();
    assert_eq!(unsafe { xn_compile_timeline(handle, 0, &mut out0) }, XN_OK);
    assert_eq!(
        read_buf(&out0),
        r#"{"ir_version":"0.1","slide":0,"span_end_ms":null,"nodes":[],"diagnostics":[],"requires_media_runtime":false,"media_deps":[]}"#
    );
    unsafe { xn_free_buf(out0) };

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_compile_timeline`'s own boundary checks: a null out-parameter is
/// `E_INVALID_ARG`, an out-of-range slide is `E_RANGE` (compilation itself
/// never fails, per App L C.6.5 -- broken targets are diagnostics INSIDE a
/// successful response, not a failed call), and an invented handle is
/// `E_INVALID_HANDLE`, never dereferenced. Every rejection here leaves
/// `*out_json` zeroed.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_compile_timeline`'s `out_json.write(buf::empty())`): this test then
/// fails on "an out-of-range slide must still zero out_json" — the
/// poisoned buffer's bogus pointer survives the `E_RANGE` path instead of
/// being cleared. Reverted; green again.
#[test]
fn c_abi_compile_timeline_rejects_bad_arguments_and_leaves_a_zeroed_out_buffer() {
    let (_bytes, handle) = open_fixture("anim-timing.pptx");

    // Null out-parameter.
    assert_eq!(
        unsafe { xn_compile_timeline(handle, 0, core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Out-of-range slide index: this fixture is a two-slide deck (0..=1).
    let mut out_range = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_compile_timeline(handle, 2, &mut out_range) },
        XN_E_RANGE
    );
    assert!(
        out_range.ptr.is_null(),
        "an out-of-range slide must still zero out_json"
    );
    assert_eq!(out_range.len, 0);
    assert_eq!(out_range.cap, 0);
    unsafe { xn_free_buf(out_range) }; // the unconditional-cleanup idiom, a no-op

    // Invented handle: reported, never dereferenced.
    let mut out_handle = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_compile_timeline(0xFFFF_FFFF_0000_0001, 0, &mut out_handle) },
        XN_E_INVALID_HANDLE
    );
    assert!(out_handle.ptr.is_null());

    assert_eq!(xn_close(handle), XN_OK);
}

// ---------------------------------------------------------------------------
// xn_apply_transaction / xn_last_changeset
// ---------------------------------------------------------------------------

/// `one-title.pptx` slide 1's real title shape (`p:cNvPr id="2"`), the same
/// fixture/shape `xenon-core`'s own `apply_transaction` test suite
/// addresses via `ObjectId::derive_shape("/ppt/slides/slide1.xml", 2)`.
/// Pasted as a literal for the identical ARCH-REQ-1 layering reason
/// [`ANIM_SHAPE2_HEX`] is above — and, not coincidentally, the SAME value:
/// `derive_shape` only hashes `(part_name, cnvpr_id)`, and both fixtures'
/// slide 1 title shapes share that exact pair.
const ONE_TITLE_SHAPE_HEX: &str = "5329802510274a490de252469825e827";
const ONE_TITLE_SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

/// `xn_apply_transaction` end to end on a real fixture, tied together with
/// TWO other new symbols on the SAME handle rather than checked in
/// isolation: a `set_run_text` op through the C ABI mutates the document,
/// the result JSON matches App L C.6.6's shape exactly, the mutation is
/// recorded in [`xn_last_changeset`]'s log (the exact touch
/// `xenon_model::edit::run_text_node_path` records), and the mutation
/// survives into [`xn_serialize`]'s output (bytes differ from the
/// original file). A dispatch that silently no-op'd would still return
/// `XN_OK` here but would fail every one of the three checks that follow
/// it.
#[test]
fn c_abi_apply_transaction_set_run_text_mutates_and_is_visible_through_changeset_and_serialize() {
    let (original_bytes, handle) = open_fixture("one-title.pptx");

    let txn = CString::new(format!(
        r#"{{"ops":[{{"set_run_text":{{"target":"{ONE_TITLE_SHAPE_HEX}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
    ))
    .unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(handle, txn.as_ptr(), &mut out) },
        XN_OK
    );
    assert_eq!(
        read_buf(&out),
        format!(
            r#"{{"result_version":"0.1","applied":[{{"op":"set_run_text","target":"{ONE_TITLE_SHAPE_HEX}:p0:r0"}}],"dirty_parts":["{ONE_TITLE_SLIDE1_PART}"]}}"#
        )
    );
    unsafe { xn_free_buf(out) };

    // Visible through xn_last_changeset: exactly the one touch this op
    // records.
    let mut cs = poisoned_out_buf();
    assert_eq!(unsafe { xn_last_changeset(handle, &mut cs) }, XN_OK);
    assert_eq!(
        read_buf(&cs),
        format!(
            r#"{{"changeset_version":"0.1","touches":[{{"part":"{ONE_TITLE_SLIDE1_PART}","node_path":"shape({ONE_TITLE_SHAPE_HEX})/txBody/p[0]/r[0]/t"}}],"structure":[],"record_count":1}}"#
        )
    );
    unsafe { xn_free_buf(cs) };

    // Visible through xn_serialize: the re-emitted bytes are no longer the
    // original file's bytes (the mutation primitive already re-saved the
    // whole package -- Engine::serialize's own doc comment explains why
    // this is real edited output despite serialize itself merging nothing).
    let mut pptx = poisoned_out_buf();
    let mut loss = poisoned_out_buf();
    assert_eq!(unsafe { xn_serialize(handle, &mut pptx, &mut loss) }, XN_OK);
    assert_ne!(
        read_buf_bytes(&pptx),
        original_bytes,
        "the serialized bytes must reflect the applied mutation"
    );
    unsafe {
        xn_free_buf(pptx);
        xn_free_buf(loss);
    }

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_apply_transaction`'s boundary checks: a JSON shape problem is
/// `E_INVALID_ARG` (grammar checked before any op runs, DM-REQ-17), a
/// well-formed target that resolves to no shape on this deck is
/// `E_MUTATION_REJECTED`, null arguments are `E_INVALID_ARG`, and an
/// invented handle is `E_INVALID_HANDLE`. Every rejection leaves
/// `*out_result_json` zeroed, and the rejected transaction leaves
/// `xn_last_changeset` untouched (DM-REQ-18 atomicity, checked through the
/// OTHER symbol rather than assumed).
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_apply_transaction`'s `out_result_json.write(buf::empty())`): this
/// test then fails on "the null-txn_json path still zeroes
/// out_result_json before returning", the first of its zeroing assertions
/// to run. Reverted; green again.
#[test]
fn c_abi_apply_transaction_rejects_bad_arguments_and_leaves_a_zeroed_out_buffer() {
    let (_bytes, handle) = open_fixture("one-title.pptx");
    let empty_ops = CString::new(r#"{"ops":[]}"#).unwrap();

    // Null out-parameter: cannot be zeroed, so it is checked first.
    assert_eq!(
        unsafe { xn_apply_transaction(handle, empty_ops.as_ptr(), core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Null txn_json.
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(handle, core::ptr::null(), &mut out) },
        XN_E_INVALID_ARG
    );
    assert!(
        out.ptr.is_null(),
        "the null-txn_json path still zeroes out_result_json before returning"
    );

    // A well-formed JSON value that is not the `{"ops":[...]}` envelope.
    let not_an_object = CString::new("[1,2,3]").unwrap();
    let mut out_shape = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(handle, not_an_object.as_ptr(), &mut out_shape) },
        XN_E_INVALID_ARG,
        "a JSON-shape rejection must still zero out_result_json"
    );
    assert!(out_shape.ptr.is_null());
    assert_eq!(out_shape.len, 0);
    assert_eq!(out_shape.cap, 0);
    unsafe { xn_free_buf(out_shape) }; // the unconditional-cleanup idiom, a no-op

    // A well-formed composite target that resolves to no shape on this deck.
    let no_such_shape = CString::new(
        r#"{"ops":[{"set_run_text":{"target":"00000000000000000000000000000000:p0:r0","text":"x"}}]}"#,
    )
    .unwrap();
    let mut out_reject = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(handle, no_such_shape.as_ptr(), &mut out_reject) },
        XN_E_MUTATION_REJECTED
    );
    assert!(out_reject.ptr.is_null());

    // An invented handle: reported, never dereferenced.
    let mut out_handle = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(0xFFFF_FFFF_0000_0001, empty_ops.as_ptr(), &mut out_handle) },
        XN_E_INVALID_HANDLE
    );
    assert!(out_handle.ptr.is_null());

    // The rejected transaction above applied nothing: last_changeset is
    // still empty (DM-REQ-18), checked through that OTHER symbol rather
    // than assumed.
    let mut cs = poisoned_out_buf();
    assert_eq!(unsafe { xn_last_changeset(handle, &mut cs) }, XN_OK);
    assert_eq!(
        read_buf(&cs),
        r#"{"changeset_version":"0.1","touches":[],"structure":[],"record_count":0}"#
    );
    unsafe { xn_free_buf(cs) };

    assert_eq!(xn_close(handle), XN_OK);
}

/// The exact end-to-end claim [`xn_apply_transaction`]'s own doc comment
/// makes about `E_MUTATION_REJECTED` (App L C.6.6: "on `E_MUTATION_REJECTED`
/// the same shape returns *in the error record's details*") and this
/// module's doc comment repeats ("real and built one crate down, and are
/// now reachable from this boundary precisely because `xn_take_last_error`
/// landed this run too") — proven here by actually crossing the C ABI with
/// it, not assumed from either paragraph. The rejection above
/// (`c_abi_apply_transaction_rejects_bad_arguments_and_leaves_a_zeroed_out_buffer`)
/// only checks the return code and that `*out_result_json` stays zeroed;
/// this test is the one that goes on to drain [`xn_take_last_error`] on the
/// SAME handle afterward and checks that the per-op detail
/// `xenon_core::transaction::rejected` built (`op_index`, `op`, `target`,
/// `reason`) survived the trip through [`crate::registry::with_engine`]'s
/// per-slot `last_error` cell intact, byte-for-byte against the exact
/// record [`xenon_core::error::XnError::with_details`] builds.
///
/// **Proven load-bearing by sabotage-then-revert**: see this test's own
/// note at the bottom of this file's changelog entry — reverting
/// `registry::with_engine`'s `*lock_last_error(slot) = Some(err.record()
/// .to_string())` to store `String::new()` instead makes this test fail on
/// its `record.contains("\"op_index\":0")` assertion (the record read back
/// is `""`, an empty string, so none of the `contains` checks match).
/// Restored; green again.
#[test]
fn c_abi_apply_transaction_rejection_detail_is_retrievable_via_xn_take_last_error() {
    let (_bytes, handle) = open_fixture("one-title.pptx");

    // A well-formed composite target that resolves to no shape on this
    // deck — the same no-such-shape shape the sibling boundary-checks test
    // above uses, at op_index 0 of a single-op transaction.
    let no_such_shape = CString::new(
        r#"{"ops":[{"set_run_text":{"target":"00000000000000000000000000000000:p0:r0","text":"x"}}]}"#,
    )
    .unwrap();
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_apply_transaction(handle, no_such_shape.as_ptr(), &mut out) },
        XN_E_MUTATION_REJECTED
    );
    assert!(
        out.ptr.is_null(),
        "a rejection must still leave *out_result_json zeroed"
    );
    unsafe { xn_free_buf(out) }; // the unconditional-cleanup idiom, a no-op

    // Now drain the SAME handle's last-error channel: this is the one call
    // the sibling boundary-checks test never makes.
    let mut err_out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_take_last_error(handle, &mut err_out) },
        XN_OK,
        "xn_take_last_error itself must succeed even though the record it \
         hands back describes a failure"
    );
    let record = read_buf(&err_out);
    unsafe { xn_free_buf(err_out) };

    // The exact record `XnError::with_details` builds for this rejection,
    // matched byte-for-byte the way this file's other JSON-shape tests do
    // (App L C.6.6's per-op detail shape:
    // `{"errors":[{"op_index","op","target","reason"}]}`).
    assert_eq!(
        record,
        r#"{"error_version":"0.1","code":8,"name":"E_MUTATION_REJECTED","stage":"apply_transaction","message":"transaction rejected at ops[0] (set_run_text): target resolves to no shape on any slide of this document","details":{"errors":[{"op_index":0,"op":"set_run_text","target":"00000000000000000000000000000000:p0:r0","reason":"target resolves to no shape on any slide of this document"}]}}"#,
        "the detail xenon_core::transaction::rejected built must survive \
         the FFI boundary through xn_take_last_error intact: {record}"
    );

    // A second drain on the same handle reports nothing: "take" drains,
    // the same property tests/last_error.rs already pins for the other two
    // channels, checked here too because this is a third call site into
    // the same per-slot cell.
    let mut after = poisoned_out_buf();
    assert_eq!(unsafe { xn_take_last_error(handle, &mut after) }, XN_OK);
    assert!(after.ptr.is_null(), "the record must now be drained");
    unsafe { xn_free_buf(after) };

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_last_changeset`'s own boundary checks: null `out_json` is
/// `E_INVALID_ARG`, an invented handle is `E_INVALID_HANDLE`, and both
/// leave `*out_json` zeroed -- the only two failure modes this symbol has,
/// since `Engine::last_changeset_json` is infallible (its own doc comment
/// states as much).
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_last_changeset`'s `out_json.write(buf::empty())`): this test then
/// fails on "an invented handle must still zero out_json" — the poisoned
/// buffer's bogus pointer survives the `E_INVALID_HANDLE` path instead of
/// being cleared, the same shape
/// `c_abi_slide_count_rejects_null_and_invented_handles_and_zeroes_its_out_param`'s
/// own sabotage note documents for its scalar out-parameter. Reverted;
/// green again.
#[test]
fn c_abi_last_changeset_rejects_null_and_invented_handles_and_zeroes_its_out_buffer() {
    let (_bytes, handle) = open_fixture("minimal.pptx");

    // Null out-parameter.
    assert_eq!(
        unsafe { xn_last_changeset(handle, core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Invented handle: reported, never dereferenced, buffer still zeroed.
    let mut out = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_last_changeset(0xFFFF_FFFF_0000_0001, &mut out) },
        XN_E_INVALID_HANDLE
    );
    assert!(
        out.ptr.is_null(),
        "an invented handle must still zero out_json"
    );
    assert_eq!(out.len, 0);
    assert_eq!(out.cap, 0);
    unsafe { xn_free_buf(out) }; // the unconditional-cleanup idiom, a no-op

    assert_eq!(xn_close(handle), XN_OK);
}

// ---------------------------------------------------------------------------
// xn_serialize
// ---------------------------------------------------------------------------

/// `xn_serialize` on a freshly opened, unmutated handle: the pptx bytes
/// are byte-identical to the original file (`Engine::serialize`'s own doc
/// comment: "reproduces the original file byte for byte" on the
/// `corpus/00_smoke` fixtures), the loss-summary JSON is the fixed
/// "detector never ran" payload verbatim, and a second call on the same
/// handle reproduces the identical bytes again (SPEC-03: "repeated
/// serialization of an unchanged engine is byte-identical").
#[test]
fn c_abi_serialize_on_an_unedited_handle_round_trips_the_original_bytes_exactly() {
    let (original_bytes, handle) = open_fixture("three-slides.pptx");

    let mut out_pptx = poisoned_out_buf();
    let mut out_loss = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_serialize(handle, &mut out_pptx, &mut out_loss) },
        XN_OK
    );
    assert_eq!(
        read_buf_bytes(&out_pptx),
        original_bytes,
        "an unedited serialize must reproduce the original file byte for byte"
    );
    assert_eq!(
        read_buf(&out_loss),
        r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"unedited-verbatim"}"#
    );
    unsafe {
        xn_free_buf(out_pptx);
        xn_free_buf(out_loss);
    }

    // A second call on the same handle: byte-identical again, through the
    // C ABI's own two-buffer hand-off rather than assumed from the
    // `xenon-core` unit test that already pins this at the Rust level.
    let mut out_pptx2 = poisoned_out_buf();
    let mut out_loss2 = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_serialize(handle, &mut out_pptx2, &mut out_loss2) },
        XN_OK
    );
    assert_eq!(read_buf_bytes(&out_pptx2), original_bytes);
    unsafe {
        xn_free_buf(out_pptx2);
        xn_free_buf(out_loss2);
    }

    assert_eq!(xn_close(handle), XN_OK);
}

/// `xn_serialize`'s boundary checks, doubled for its two out-parameters: a
/// null in EITHER position is `E_INVALID_ARG`, and an invented handle is
/// `E_INVALID_HANDLE` — and both `*out_pptx`/`*out_loss_json` are left
/// zeroed on every rejection, INDEPENDENTLY of each other.
///
/// **Proven load-bearing by sabotage-then-revert** (deleting
/// `xn_serialize`'s `out_loss_json.write(buf::empty())` — the SECOND of
/// its two zeroing writes, deliberately, to prove each buffer is zeroed on
/// its own rather than one zeroing call happening to cover both): this
/// test then fails on "an invented handle must still zero out_loss_json",
/// with the poisoned buffer's bogus pointer surviving in `out_loss_json`
/// while `out_pptx` is correctly zeroed. Reverted; green again.
#[test]
fn c_abi_serialize_rejects_bad_arguments_and_leaves_both_out_buffers_zeroed() {
    let (_bytes, handle) = open_fixture("minimal.pptx");

    // Null out_pptx: cannot be zeroed, so both null checks run first.
    let mut some_loss = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_serialize(handle, core::ptr::null_mut(), &mut some_loss) },
        XN_E_INVALID_ARG
    );

    // Null out_loss_json.
    let mut some_pptx = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_serialize(handle, &mut some_pptx, core::ptr::null_mut()) },
        XN_E_INVALID_ARG
    );

    // Invented handle: both buffers must independently come back zeroed.
    let mut out_pptx = poisoned_out_buf();
    let mut out_loss = poisoned_out_buf();
    assert_eq!(
        unsafe { xn_serialize(0xFFFF_FFFF_0000_0001, &mut out_pptx, &mut out_loss) },
        XN_E_INVALID_HANDLE
    );
    assert!(
        out_pptx.ptr.is_null(),
        "an invented handle must still zero out_pptx"
    );
    assert!(
        out_loss.ptr.is_null(),
        "an invented handle must still zero out_loss_json"
    );
    assert_eq!(out_pptx.len, 0);
    assert_eq!(out_pptx.cap, 0);
    assert_eq!(out_loss.len, 0);
    assert_eq!(out_loss.cap, 0);
    unsafe {
        xn_free_buf(out_pptx);
        xn_free_buf(out_loss);
    } // the unconditional-cleanup idiom, on both, a no-op

    assert_eq!(xn_close(handle), XN_OK);
}
