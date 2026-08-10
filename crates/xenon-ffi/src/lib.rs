//! xenon-ffi: the 14-symbol C ABI (SPEC-07, Appendix L C.3/C.7).
//! The ONLY crate where `unsafe` is permitted (slot registry + buffer
//! handoff); every unsafe block carries the safety-comment template
//! (App H PR checklist).
//!
//! `deny`, not `forbid`, because [`abi`] — and nothing else in this crate —
//! opts out with a single visible `#[allow(unsafe_code)]`. See that module's
//! own doc comment, and `Cargo.toml`'s comment on why the workspace-wide
//! `forbid` had to stop being inherited by this one crate for that to be
//! possible at all.
#![deny(unsafe_code)]

//! **Current status (this run)**: **four** of App L C.3's fourteen
//! `extern "C"` symbols exist — [`abi::xn_open`], [`abi::xn_model_view`],
//! [`abi::xn_free_buf`], [`abi::xn_close`] — over a real, generation-checked
//! slot registry ([`registry`]).
//!
//! Those four were chosen as the *spine*: a handle cannot exist without
//! `xn_open`, cannot be released without `xn_close`, no output buffer can be
//! released without `xn_free_buf`, and `xn_model_view` is what makes the
//! other three worth having — App L C.3's own parenthetical routes
//! `slide_size`, `version`, and `schema_versions` through `model_view`'s
//! read-only `"meta"` kind, so one symbol carries three of the capabilities
//! the parity suite asserts. Every remaining symbol is a variation on the
//! same template over the same registry.
//!
//! **The ten that do not exist**: `xn_get_library_info`,
//! `xn_take_last_error`, `xn_cancel`, `xn_slide_count`, `xn_render_png`,
//! `xn_verify`, `xn_compile_timeline`, `xn_apply_transaction`,
//! `xn_last_changeset`, `xn_serialize`. Two distinct reasons, worth keeping
//! apart:
//! * `xn_take_last_error` and `xn_get_library_info` are blocked by nothing —
//!   they are simply not in this slice. `xn_take_last_error` is the most
//!   valuable next one: every failure path below already builds a full
//!   API-REQ-27 record and currently throws it away, so a C caller sees
//!   `E_INVALID_ARG` without learning *which* argument.
//! * `xn_cancel`, `xn_render_png`, `xn_verify`, `xn_compile_timeline`,
//!   `xn_apply_transaction`, `xn_last_changeset`, `xn_serialize` have no
//!   `xenon_core::engine::Engine` method to call yet (that facade implements
//!   `open`, `slide_count`, and `model_view` and nothing else — see its own
//!   doc comment). Exporting them now would mean exporting stubs.
//! * `xn_slide_count` is a third case: the engine method exists, and the
//!   symbol is a five-line `uint32_t*` out-param wrapper. It is left out only
//!   to keep this slice at four symbols; `model_view`'s `"meta"` kind already
//!   carries the same number across the boundary, so nothing is *unreachable*
//!   for a C caller without it.
//!
//! No `include/xenon.h` is checked in yet either, so App L C.5's P0-16
//! closure evidence (a header compiling under C99 and C++, a C example
//! program, the cbindgen golden diff) remains entirely open — the ABI is
//! proven from Rust-side calls constructed exactly as a C caller constructs
//! them, which is strictly weaker than compiling and linking real C.
//!
//! The crate also still re-exports the real `Engine` facade and the frozen
//! error catalog. Those had to be implemented in `xenon-core` rather than
//! here: `crates/xenon-core/tests/layer_check.rs`'s ARCH-REQ-1 edge set only
//! allows this crate to depend on `xenon-core`, never on `xenon-model`/
//! `xenon-opc`/`xenon-xml` directly, and a real `Engine::open` has to call
//! `xenon_model::package::Package::open`. See `xenon_core::engine`'s own doc
//! comment for the full reasoning. The `XnHandle`/slot-registry validation
//! and `catch_unwind` this crate promised to wrap around those types is now
//! [`registry`] and [`guard`] respectively; the Rust-level contract
//! underneath did not change.
#[allow(unsafe_code)]
pub mod abi;
pub mod guard;
pub mod registry;

pub use guard::call_guarded;
pub use registry::XnHandle;
pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{map_container_error, map_package_error, XnCode, XnError};

/// [`Engine::open`], run through [`call_guarded`] (stage `"open"`). This is
/// the panic-contained entry point [`abi::xn_open`] reaches (via
/// [`registry::open_handle`], which calls the same seam) rather than
/// `Engine::open` directly --- identical behavior on every path
/// `Engine::open` itself already covers (validation errors, container errors,
/// success), plus ARCH-REQ-12's containment for a panic this crate does not
/// control (e.g. one from a transitive dependency).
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
