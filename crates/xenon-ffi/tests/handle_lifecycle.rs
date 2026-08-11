//! App L C.3/C.6.8 handle lifecycle: use-after-close, double close, and
//! the slot-reuse ABA case, driven through the real `extern "C"` symbols on
//! a real `.pptx`.
//!
//! **Why this file holds exactly one `#[test]`.** App L C.3's registry is
//! process-global by design — SPEC-02's requirements register calls it "the
//! single sanctioned exception to ARCH-REQ-3's no-global-mutable-state
//! rule". `cargo test` runs the `#[test]` functions of one binary as
//! concurrent threads of one process, so two lifecycle tests in this file
//! would be racing for the same slots, and the assertions below are
//! precisely the ones that depend on *which* slot a handle names and *what
//! generation counter that slot currently holds*. Splitting them into
//! separate `#[test]`s would make them intermittently pass for the wrong
//! reason (a generation mismatch caused by the other test rather than by
//! the code under test), which is the failure mode a sabotage check cannot
//! see. One test function, run in its own binary, is deterministic.
//! `tests/c_abi.rs` holds the assertions that do not depend on slot
//! identity and can therefore run in parallel.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{xn_close, xn_model_view, xn_open, XnBlob, XnBuf};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::registry::XnHandle;

const XN_OK: i32 = 0;
const XN_E_INVALID_HANDLE: i32 = 14;

fn corpus_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name)
}

fn open_fixture(bytes: &[u8]) -> XnHandle {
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
    assert_eq!(rc, XN_OK, "xn_open must succeed on a real fixture");
    handle
}

fn meta(handle: XnHandle) -> Result<String, i32> {
    let query = CString::new(r#"{"kind":"meta"}"#).unwrap();
    let mut out = XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    };
    let rc = unsafe { xn_model_view(handle, query.as_ptr(), &mut out) };
    if rc != XN_OK {
        assert!(
            out.ptr.is_null(),
            "a failing xn_model_view must still have zeroed out_json"
        );
        return Err(rc);
    }
    let bytes = unsafe { core::slice::from_raw_parts(out.ptr, out.len) };
    let json = core::str::from_utf8(bytes).unwrap().to_string();
    unsafe { xn_free_buf(out) };
    Ok(json)
}

#[test]
fn c_abi_handle_lifecycle_close_retires_the_handle_and_slot_reuse_is_not_aba() {
    let three = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
    let one = fs::read(corpus_path("one-title.pptx")).expect("read fixture");

    // ---- 1. A live handle ------------------------------------------------
    let h1 = open_fixture(&three);
    let slot1 = h1 >> 32;
    let gen1 = h1 as u32;
    assert_ne!(h1, 0, "0 is the permanently-invalid handle");
    assert_eq!(
        gen1 % 2,
        1,
        "App L C.3 registry invariant: a LIVE slot carries an ODD generation \
         (got {gen1}), which is what makes the all-zero handle unusable even \
         against a never-allocated slot"
    );
    assert!(meta(h1).unwrap().contains(r#""slide_count":3"#));

    // ---- 2. Close, then every way of using the dead handle ---------------
    assert_eq!(xn_close(h1), XN_OK, "first close returns XN_OK");
    assert_eq!(
        xn_close(h1),
        XN_E_INVALID_HANDLE,
        "App L C.6.8: XN_OK on first close, E_INVALID_HANDLE after -- \
         teardown code may call it unconditionally"
    );
    assert_eq!(
        meta(h1),
        Err(XN_E_INVALID_HANDLE),
        "use-after-close must be a defined failure, not a read of freed state"
    );

    // ---- 3. A forged handle that matches the freed slot's counter --------
    // After the close above, the slot's generation counter has been bumped
    // to `gen1 + 1` (even = free). A caller cannot normally learn that
    // value, but a corrupted or brute-forced handle can hold it, and the
    // generation compare alone would then admit it. The slot's FREE state
    // is the second, independent check that rejects it.
    let forged = h1 + 1;
    assert_eq!(forged >> 32, slot1, "forged handle must name the same slot");
    assert_eq!(
        meta(forged),
        Err(XN_E_INVALID_HANDLE),
        "a handle whose generation matches a FREED slot's current counter \
         must still be rejected"
    );
    assert_eq!(xn_close(forged), XN_E_INVALID_HANDLE);

    // ---- 4. Slot reuse must not resurrect the old handle (ABA) ----------
    // This is the case App L C.3 calls out as the reason handles are
    // integers rather than pointers: "a pointer-based registry cannot
    // detect stale-pointer reuse, because the caller never holds the
    // generation to compare."
    let h2 = open_fixture(&one);
    assert_eq!(
        h2 >> 32,
        slot1,
        "the freed slot must be reused (this is what makes the ABA case real)"
    );
    assert_ne!(
        h1, h2,
        "the reused slot must issue a DIFFERENT handle value"
    );
    assert_eq!(
        h2 as u32 % 2,
        1,
        "the reissued handle's generation must again be odd (live)"
    );
    assert!(
        meta(h2).unwrap().contains(r#""slide_count":1"#),
        "the new handle must address the NEW document (1 slide), not the old one"
    );
    assert_eq!(
        meta(h1),
        Err(XN_E_INVALID_HANDLE),
        "the retired handle must NOT address the new engine now occupying its slot"
    );

    assert_eq!(xn_close(h2), XN_OK);
}
