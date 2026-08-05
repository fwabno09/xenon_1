//! xenon-ffi: the 14-symbol C ABI (SPEC-07, Appendix L C.7).
//! The ONLY crate where `unsafe` is permitted (slot registry + buffer handoff);
//! every unsafe block carries the safety-comment template (App H PR checklist).
#![deny(unsafe_code)] // flipped to allow-with-comments when the registry lands (W2)

//! **Current status (this run)**: no `extern "C"` symbols exist yet — the
//! slot registry, `XnHandle`, and the fourteen `xn_*` entry points are all
//! still future work (App L C.3/C.7). What exists so far is a thin,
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
pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{map_container_error, map_package_error, XnCode, XnError};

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
}
