//! xenon-ffi: the 14-symbol C ABI (SPEC-07, Appendix L C.7).
//! The ONLY crate where `unsafe` is permitted (slot registry + buffer handoff);
//! every unsafe block carries the safety-comment template (App H PR checklist).
#![deny(unsafe_code)] // per-item `#[allow(unsafe_code)]` + a SAFETY comment at each real unsafe use (see src/abi.rs)

//! **Status as of SPEC-02 round 2**: no `extern "C"` symbols existed yet —
//! the slot registry, `XnHandle`, and the fourteen `xn_*` entry points
//! were all still future work (App L C.3/C.7). What existed was a thin,
//! zero-`unsafe` re-export of the real `Engine` facade and the frozen
//! error catalog, both of which had to be implemented in `xenon-core`
//! rather than here: `crates/xenon-core/tests/layer_check.rs`'s
//! ARCH-REQ-1 edge set only allows this crate to depend on `xenon-core`,
//! never on `xenon-model`/`xenon-opc`/`xenon-xml` directly, and a real
//! `Engine::open` has to call `xenon_model::package::Package::open`. See
//! `xenon_core::engine`'s own doc comment for the full reasoning. This
//! crate's job, once the C ABI itself lands, is to wrap these same types
//! behind `XnHandle`/slot-registry validation and `catch_unwind` — the
//! Rust-level contract underneath does not change.
//!
//! Round 2's own slice (ARCH-REQ-12) landed the `catch_unwind` half of
//! that promise ahead of the `extern "C"` symbols themselves — see
//! [`guard::call_guarded`] and [`open_guarded`] — but its own honest scope
//! note said there was "no real foreign-language call across which an
//! actual unguarded unwind could be demonstrated": every test called
//! `call_guarded`/`open_guarded` as a plain safe Rust function, never
//! through a genuine `extern "C"` frame, because zero such items existed
//! anywhere in this crate.
//!
//! **This run (SPEC-02 round 3)**: [`abi::xn_open_and_slide_count`] is
//! this crate's first real `#[no_mangle] pub unsafe extern "C" fn` — a
//! single-call, handle-free open-and-slide-count operation, deliberately
//! not one of the frozen fourteen `xn_*` symbols (those need API-REQ-24's
//! full `XnHandle`/slot-registry machinery, still unbuilt). It exists to
//! close round 2's own gap: proving [`guard::call_guarded`]'s containment
//! holds at a genuine `extern "C"` ABI frame, not only inside a plain
//! Rust closure — see [`abi`]'s own module doc comment for the full
//! reasoning and [`abi`]'s test suite for the proof (a synthetic panic,
//! triggered through a raw function pointer typed exactly as a foreign
//! caller would see it, converts to `E_INTERNAL` rather than unwinding
//! past that frame or aborting the process).
pub mod abi;
pub mod guard;

pub use guard::call_guarded;
pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{map_container_error, map_package_error, XnCode, XnError};

/// [`Engine::open`], run through [`call_guarded`] (stage `"open"`). This is
/// the panic-contained entry point a future `xn_open` C symbol calls
/// through rather than `Engine::open` directly --- identical behavior on
/// every path `Engine::open` itself already covers (validation errors,
/// container errors, success), plus ARCH-REQ-12's containment for a panic
/// this crate does not control (e.g. one from a transitive dependency).
pub fn open_guarded(blobs: &[Blob<'_>], opts_json: &str) -> Result<Engine, XnError> {
    call_guarded("open", || Engine::open(blobs, opts_json))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// The re-export itself is the thing under test here (the rich
    /// mapping/slide-count logic already has its own tests in
    /// `xenon-core`): open a real fixture and read the catalog error
    /// surface entirely through `xenon_ffi`'s own public names, proving
    /// this crate's binding layer is a real, usable facade today, not
    /// just a `pub use` that happens to compile.
    #[test]
    fn ffi_facade_reexports_a_working_engine_and_error_catalog() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join("three-slides.pptx");
        let bytes = fs::read(path).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = Engine::open(&blobs, "{}").expect("open real fixture via xenon_ffi");
        assert_eq!(engine.slide_count(), 3);

        let bad = [Blob {
            name: "document",
            bytes: &[],
        }];
        let err = Engine::open(&bad, "{}").expect_err("zero-length document must be rejected");
        assert_eq!(err.code(), XnCode::InvalidArg.as_i32());
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    fn corpus_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    /// ARCH-REQ-12 end-to-end: [`open_guarded`] on a real, valid fixture
    /// behaves identically to calling [`Engine::open`] directly (the
    /// containment wrapper changes nothing on the success path).
    #[test]
    fn open_guarded_opens_a_real_fixture_exactly_like_engine_open() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = open_guarded(&blobs, "{}").expect("open_guarded must succeed on a valid file");
        assert_eq!(engine.slide_count(), 3);
    }

    /// ARCH-REQ-12 end-to-end, error path: [`open_guarded`] on real
    /// caller-input-error bytes (CFB/OLE encryption signature) must report
    /// the SAME catalog code `Engine::open` reports directly --- the guard
    /// must not remap a real, non-panic error onto `E_INTERNAL`.
    #[test]
    fn open_guarded_preserves_the_real_catalog_code_for_a_real_error_input() {
        let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        bytes.extend(std::iter::repeat_n(0u8, 504));
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let direct = Engine::open(&blobs, "{}").expect_err("CFB signature must be rejected");
        let guarded = open_guarded(&blobs, "{}").expect_err("CFB signature must be rejected");
        assert_eq!(guarded.code(), direct.code());
        assert_eq!(guarded.name(), "E_ENCRYPTED");
        assert_ne!(
            guarded.code(),
            XnCode::Internal.as_i32(),
            "a real caller-input error must not be remapped to E_INTERNAL"
        );
    }
}
