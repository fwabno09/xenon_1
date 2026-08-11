//! The fixed-slot-table bound App L C.3 specifies ("the registry is a fixed
//! slot table"), proven by actually exhausting it through `xn_open`.
//!
//! **Why this is worth a whole test binary.** `crates/xenon-ffi/src/
//! registry.rs` documents a hard capacity and an `E_RESOURCE` result when
//! it is reached. Without this test that return is unreachable code in the
//! one crate allowed to write `unsafe` — and an unreachable-in-practice
//! error path is exactly where a "just grow the Vec" edit lands unnoticed,
//! which would quietly break the fixed-table property the ABA argument in
//! `registry.rs` leans on (a reallocated table moves slots).
//!
//! Like `tests/handle_lifecycle.rs` this is deliberately a single `#[test]`
//! in its own binary: it consumes *every* slot in the process-global
//! registry, so any concurrently-running test in the same binary would be
//! starved and would fail for a reason that has nothing to do with the code
//! under test. It also closes every handle it opened, in the order it
//! opened them, and re-opens afterwards to prove the table recovers rather
//! than being permanently poisoned by having been filled once.
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{xn_close, xn_open, XnBlob};
use xenon_ffi::registry::XnHandle;

const XN_OK: i32 = 0;
const XN_E_RESOURCE: i32 = 4;

/// `registry::SLOT_COUNT`, restated as a literal. It is private to the
/// crate, and importing it would make this test tautological: the point is
/// that the *documented* capacity is the one a caller actually observes.
const EXPECTED_SLOT_COUNT: usize = 256;

fn open_minimal(bytes: &[u8]) -> Result<XnHandle, i32> {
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
    if rc == XN_OK {
        Ok(handle)
    } else {
        assert_eq!(
            handle, 0,
            "a failing xn_open must still have zeroed the out-parameter"
        );
        Err(rc)
    }
}

#[test]
fn c_abi_open_reports_e_resource_when_the_fixed_slot_table_is_full() {
    let bytes = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join("minimal.pptx"),
    )
    .expect("read fixture");

    // ---- Fill the table exactly to capacity ------------------------------
    let mut handles: Vec<XnHandle> = Vec::with_capacity(EXPECTED_SLOT_COUNT);
    for index in 0..EXPECTED_SLOT_COUNT {
        match open_minimal(&bytes) {
            Ok(handle) => handles.push(handle),
            Err(rc) => panic!(
                "open #{index} failed with {rc}, but the table should hold \
                 {EXPECTED_SLOT_COUNT} live engines"
            ),
        }
    }

    // Every handle must be distinct: `allocate` claims a *different* slot
    // each time, so filling the table cannot be achieved by overwriting.
    let mut sorted = handles.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        EXPECTED_SLOT_COUNT,
        "every live engine must have its own handle value"
    );

    // ---- One more open must be refused, not absorbed ---------------------
    assert_eq!(
        open_minimal(&bytes),
        Err(XN_E_RESOURCE),
        "a full fixed slot table is E_RESOURCE (a caller leaking handles), \
         never a silently grown table and never an evicted engine"
    );

    // The refusal must not have disturbed anything already live: the FIRST
    // handle opened is the one an eviction-based implementation would have
    // stolen, so it is the one worth re-checking.
    assert_eq!(
        xn_close(handles[0]),
        XN_OK,
        "the earliest handle must still be live after a refused open"
    );

    // ---- The freed slot is immediately reusable --------------------------
    let replacement = open_minimal(&bytes).expect("one slot was just freed");
    assert!(
        !handles[1..].contains(&replacement),
        "the reissued handle must not collide with a still-live one"
    );

    // ---- Clean up: the table must end empty ------------------------------
    for handle in handles.into_iter().skip(1) {
        assert_eq!(xn_close(handle), XN_OK);
    }
    assert_eq!(xn_close(replacement), XN_OK);

    // And a fresh open must succeed again -- being filled once must not
    // leave the table permanently unusable.
    let after = open_minimal(&bytes).expect("the table must recover fully");
    assert_eq!(xn_close(after), XN_OK);
}
