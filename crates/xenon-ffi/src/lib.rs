//! xenon-ffi: the 14-symbol C ABI (SPEC-07, Appendix L C.7).
//! The ONLY crate where `unsafe` is permitted (slot registry + buffer handoff);
//! every unsafe block carries the safety-comment template (App H PR checklist).
#![deny(unsafe_code)] // per-site `#[allow(unsafe_code)]` + SAFETY comments (see Cargo.toml)

//! **Current status: seven `extern "C"` symbols exist** —
//! [`abi::xn_open`], [`abi::xn_close`], [`abi::xn_model_view`],
//! [`buf::xn_free_buf`], and, added by the run that wrote this paragraph,
//! [`lasterr::xn_take_last_error`], [`lasterr::xn_version`], and
//! [`info::xn_get_library_info`]. The first four are a spine rather than a
//! sample: between them they stand up the App L C.3 slot registry and its
//! generation-checked handle validation ([`registry`]), the `XnBuf`
//! allocate/hand-off/free ownership cycle ([`buf`]), C.3's fixed
//! precondition order, and ARCH-REQ-12 panic containment ([`guard`]). The
//! three new ones make that spine *diagnosable* rather than merely
//! callable: a caller can now negotiate versions before it opens anything
//! (C.13) and can retrieve the API-REQ-27 record behind any failing
//! `int32_t` (C.6.8) instead of being told only which error class
//! occurred.
//!
//! **`xn_cancel` is still absent, and that is a dependency rather than a
//! decision.** App L C.3 defines it as "increments the slot's cancel
//! epoch". No such epoch exists in `xenon-core` on this branch's base
//! commit — `crates/xenon-core/src/cancel.rs` does not exist there and
//! `Engine::cancel_handle` is described by `engine.rs`'s own doc comment
//! as "still unimplemented". An FFI-local epoch invented here would be a
//! second mechanism that no operation polls: a symbol returning `XN_OK`
//! while cancelling nothing. The remaining symbols are inventoried by name
//! in [`abi`]'s own module doc comment. There is no `include/xenon.h` and
//! no `cbindgen` golden either — see [`abi`] for why that is an
//! ARCH-REQ-18 intake question, not something this slice could settle.
//!
//! **The lint flip this required.** SPEC-02 ARCH-REQ-13 forbids `unsafe` in
//! engine crates and App L C.3 names this crate as the single sanctioned
//! exception ("The FFI crate is the workspace's only `unsafe`"). Inheriting
//! `[workspace.lints]` made that exception unusable — `forbid` cannot be
//! overridden, so even a commented per-site `#[allow(unsafe_code)]` was a
//! hard `error[E0453]`. `crates/xenon-ffi/Cargo.toml` now spells the lints
//! table out locally with exactly one difference from the workspace's
//! (`deny`, not `forbid`); that file's comment carries the verbatim error
//! and the full reasoning. Undeclared `unsafe` still fails this crate's
//! build.
//!
//! Everything above sits on a zero-`unsafe` re-export of the real `Engine`
//! facade and the frozen error catalog, both of which had to be implemented
//! in `xenon-core` rather than here: `crates/xenon-core/tests/layer_check.rs`'s
//! ARCH-REQ-1 edge set only allows this crate to depend on `xenon-core`,
//! never on `xenon-model`/`xenon-opc`/`xenon-xml` directly, and a real
//! `Engine::open` has to call `xenon_model::package::Package::open`. See
//! `xenon_core::engine`'s own doc comment for the full reasoning.
pub mod abi;
pub mod buf;
pub mod guard;
pub mod info;
pub mod lasterr;
pub mod registry;

pub use abi::{xn_close, xn_model_view, xn_open, XnBlob, XnBuf};
pub use buf::xn_free_buf;
pub use guard::call_guarded;
pub use info::{xn_get_library_info, XN_API_MAJOR, XN_API_MINOR};
pub use lasterr::{xn_take_last_error, xn_version};
pub use registry::XnHandle;
pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{map_container_error, map_package_error, XnCode, XnError};

/// [`Engine::open`], run through [`call_guarded`] (stage `"open"`). This is
/// the panic-contained entry point [`abi::xn_open`] calls through rather
/// than `Engine::open` directly --- identical behavior on every path
/// `Engine::open` itself already covers (validation errors, container
/// errors, success), plus ARCH-REQ-12's containment for a panic this crate
/// does not control (e.g. one from a transitive dependency). It predates
/// the C symbol and stays `pub` because it is also the Rust-level
/// entry point a `xenon-core` consumer that wants containment without a
/// handle can use; `xn_open` calling it (rather than re-wrapping
/// `Engine::open` in a second, parallel `call_guarded`) is what keeps the
/// two from drifting.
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
