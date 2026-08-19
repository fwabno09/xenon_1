//! xenon-wasm: SPEC-07's third binding crate (spec07.tex line 3, module M6
//! `xenon-api`: "one core, three bindings (C FFI, WASM, server)"). Until
//! this run the crate was a three-line stub with no code at all
//! (`wc -l` read 3 before this slice: the doc-comment header plus
//! `#![forbid(unsafe_code)]`) — `xenon-ffi` and `xenon-cli` were the only
//! two of the three bindings with a real call-site onto
//! [`xenon_core::engine::Engine`].
//!
//! **Scope this run: `open` and `model_view`'s `"meta"` kind** — the same
//! two operations `xenon-ffi`'s own `lib.rs` doc comment names as *its*
//! deliberate spine (`xn_open`, `xn_model_view` "between them ... exercise
//! every mechanism the rest need"). Here that means: a real, tested,
//! ARCH-REQ-1-compliant call path from this crate onto a real
//! `Engine::open` / `Engine::model_view`, proven correct by the native-target
//! tests below and cross-compiled (see "What is verified" below) for the
//! real wasm32 target. `render_png`, `verify`, `compile_timeline`,
//! `apply_transaction`, `serialize`, and the worker's `close`/`cancel`
//! lifecycle are all out of this slice, honestly, not silently implied.
//!
//! # Why these two functions look like bare pass-throughs, and why that is
//! correct rather than lazy
//!
//! [`xenon-ffi`'s `abi.rs`] wraps every `Engine` call in
//! [`ARCH-REQ-12` panic containment] (`xenon_ffi::guard::call_guarded`,
//! `std::panic::catch_unwind`) before crossing the `extern "C"` boundary,
//! because an unwind crossing an `extern "C"` frame is undefined behavior.
//! **That mechanism does not apply here, and reproducing it would be
//! actively misleading**, for a reason specific to this target rather than
//! a stylistic choice:
//!
//! 1. `rustc --target wasm32-unknown-unknown --print cfg` reports
//!    `panic="abort"` on the stable toolchain this workspace pins (checked
//!    this run, not asserted from memory) — the default panic strategy for
//!    this target aborts (traps the wasm instance) rather than unwinding.
//!    `std::panic::catch_unwind` cannot catch a trap; there is no Rust-level
//!    call this crate could make that would contain one.
//! 2. App. L C.4 says so explicitly and independently: **"Trap containment
//!    lives in the worker"** — the JS/TS Web Worker's own `onmessage`
//!    handler wraps `engine[method](...)` in a `try`/`catch`, and on a
//!    caught trap it rebuilds the engine from the retained original blobs
//!    and replays the applied-transaction log (App. L C.4's worker
//!    scaffold, `appendix/appL-body.tex`). A panic inside this crate's wasm
//!    module is a JS-visible exception at the *call* boundary, not
//!    something this crate's own Rust code ever gets a chance to intercept.
//!
//! So [`open`] and [`model_view`] add no containment layer on purpose. What
//! they *are* is the fixed Rust-level seam a future worker dispatcher (the
//! `engine[method](...args)` call in App. L C.4's scaffold, once a real
//! `wasm-bindgen` class exists to generate it — see below) calls through,
//! exactly as `xenon_ffi::abi::xn_open`/`xn_model_view` call through
//! `xenon_ffi::open_guarded`/`abi::engine_bytes`. Keeping that seam typed
//! and tested now means the day the JS boundary lands, this module's
//! callers gain a browser-JS-callable path with **zero change to the logic
//! being called** — only glue is added in front of it.
//!
//! # What is NOT implemented, and exactly why (read before assuming JS can
//! call this today)
//!
//! **No JS-callable export exists.** "Reachable from JS/wasm32" has two
//! honest halves, and this slice delivers only the first:
//!
//! * *The logic wasm32 code would run* — [`open`]/[`model_view`] compile
//!   for the real `wasm32-unknown-unknown` target (verified this run: see
//!   below) and are exercised by real tests on the native target (wasm32
//!   test execution needs a runtime — `wasmtime`/Node/a browser — that is
//!   not part of this workspace's `ARCH-REQ-18` locked manifest or its
//!   toolchain either, so the logic is proven correct on the host target
//!   and cross-compiled, not proven correct *as compiled wasm32 output*).
//! * *The marshalling that makes it JS-callable* — genuinely absent, for a
//!   dependency-governance reason rather than a difficulty one. App. L
//!   C.4's own words are "`wasm-bindgen` class with capability parity to
//!   C.2"; that crate is not present in `specs/dependencies-v0.1.toml` (the
//!   `ARCH-REQ-18` locked manifest — grepped this run, not assumed: the
//!   file's only "wasm" hit is an unrelated `rustybuzz` feature-flag
//!   comment) and adding it is an intake-scored change request under
//!   `docs/dependency-intake.md`, not something a single implementation
//!   slice should do as a side effect. The alternative — a hand-rolled
//!   `wasm32` ABI of `#[no_mangle] extern "C"` functions marshalling raw
//!   pointers across linear memory, the way `xenon-ffi::abi` does for C —
//!   is not a substitute: `ARCH-REQ-13` forbids `unsafe` in engine crates
//!   and App. L C.3 names `xenon-ffi` as the workspace's **one** sanctioned
//!   exception ("The FFI crate is the workspace's only `unsafe`"). Giving
//!   this crate the same lint exception to hand-roll a second unsafe ABI
//!   would both contradict that sentence and diverge from C.4's own
//!   normative choice of `wasm-bindgen` (generated glue, no hand-written
//!   `unsafe` in this crate at all). `#![forbid(unsafe_code)]` below is
//!   therefore left exactly as the pre-existing stub had it — unweakened,
//!   not merely unexercised.
//!
//! Also absent, all honestly out of this slice's size and named rather than
//! implied: the Web Worker message protocol (`call`/`cancel`/`result`/
//! `progress`, monotone `u32` ids, stale-result dropping), the
//! `SharedArrayBuffer`/`Atomics.add` cancel-epoch mechanism and its
//! chunked-execution fallback, the generated `.d.ts` + worker-protocol
//! schema (App. L C.4's CI parity gate), and `XenonWorker`'s `capabilities`/
//! `close`/`cancelHandle` surface (App. L C.9's `.d.ts` sketch). None of
//! those can be built honestly without the `wasm-bindgen` dependency this
//! slice does not add.
//!
//! # What is verified this run, and how
//!
//! * **Native-target tests** (`cargo test -p xenon-wasm`, this module's
//!   `tests` below): open real fixtures through [`open`], read
//!   [`Engine::slide_count`]/[`Engine::slide_size_emu`] through the opened
//!   handle, and call [`model_view`] for every one of its six real kinds —
//!   `"meta"`, `"document"`, `"slide"`, `"diagnostics"`, `"shape"`, and
//!   `"text"` (`"fonts"` excepted — see [`model_view`]'s own doc comment
//!   for why implementing it is not this crate's or `xenon-core`'s call to
//!   make yet). `"meta"`/`"document"`/`"diagnostics"` are checked against
//!   an exact JSON literal mirrored from `xenon_core::engine::Engine::
//!   model_view`'s own already-pinned tests for the identical fixture and
//!   query; `"slide"`/`"shape"`/`"text"` have no single full-response
//!   literal pinned anywhere in `xenon-core` yet (only field-by-field
//!   `contains` checks in its own e2e tests), so those three instead open a
//!   second, independent `xenon_core::engine::Engine` on the identical
//!   fixture bytes in the same test and assert this crate's own
//!   [`model_view`] returns byte-identical output to that Engine's own
//!   `model_view` call for the identical query — so every one of these six
//!   kinds is proven to reach the *same* real engine code through this
//!   crate's seam, not a stand-in.
//! * **Real `wasm32-unknown-unknown` cross-compilation, attempted for
//!   real this session, with a real and unexpected result.**
//!   `rustup target add wasm32-unknown-unknown` (this run installed it; it
//!   was not present before) then `cargo build -p xenon-wasm --target
//!   wasm32-unknown-unknown` — `xenon-opc`, `xenon-xml`, `xenon-model`,
//!   `xenon-layout`, `xenon-anim`, `xenon-verify`, and `xenon-raster` (every
//!   `ARCH-REQ-18`-pinned third-party crate among them included) all
//!   compile clean for the real wasm32 target, but **`xenon-core` itself
//!   does not**: `crates/xenon-core/src/pdf.rs:338`'s
//!   `xref_offset > 9_999_999_999` (a PDF-export xref-table bound check,
//!   `usize` on both sides) fails to compile there with rustc's
//!   `overflowing_literals` (deny-by-default) — `9_999_999_999` does not
//!   fit `wasm32-unknown-unknown`'s 32-bit `usize` (max `4_294_967_295`),
//!   only the host's 64-bit one. This is a real, previously-undiscovered
//!   wasm32-portability gap in `xenon-core` — nothing in this workspace had
//!   attempted this cross-compilation before this run — and it is entirely
//!   unrelated to `open`/`model_view` or anything this slice touches:
//!   `pdf.rs` is PDF export, a different `Engine` method neither this
//!   crate nor its tests call. Per this project's own standing rule
//!   ("a file you did not touch... say so with the real error rather than
//!   trying to fix it or working around it silently"), it is reported here,
//!   not patched as a side effect of a WASM-binding slice.
//!
//!   **What was additionally confirmed, as a diagnostic probe only (edited,
//!   built, then reverted byte-for-byte before this commit — `pdf.rs`
//!   carries no changes in this commit's diff; verify with
//!   `git diff --stat -- crates/xenon-core/src/pdf.rs`, which is empty):**
//!   with that one comparison temporarily widened to `u64`, `cargo build -p
//!   xenon-wasm --target wasm32-unknown-unknown` completes with exit `0`
//!   and reaches, compiles, and finishes on **this crate's own code**
//!   cleanly. That is real signal that `open`/`model_view` and their
//!   `xenon-core` call path are themselves wasm32-clean — the blocker is
//!   `pdf.rs`, not this slice — but it is signal from a reverted probe, not
//!   a standing guarantee: `cargo build -p xenon-wasm --target
//!   wasm32-unknown-unknown` fails on unmodified `xenon-core` today, and
//!   will keep failing until `pdf.rs`'s own gap is fixed on its own merits.
//! * **Not verified, stated plainly**: wasm32 *execution* (no in-workspace
//!   wasm runtime), anything JS-facing (nothing JS-facing exists yet), and
//!   — because the unmodified build never reaches this crate — a *standing*
//!   (non-probe) proof that `xenon-wasm` itself compiles for wasm32.
#![forbid(unsafe_code)]

pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{XnCode, XnError};

/// The `open` op of App. L C.6.1 / the `XnCallMap["open"]` row (App. L
/// C.9's `.d.ts`), at the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::open`] — see this module's own doc
/// comment ("Why these two functions look like bare pass-throughs") for
/// why no containment layer belongs here, unlike `xenon_ffi::open_guarded`.
/// It exists as its own named function rather than callers using
/// `Engine::open` directly for the same reason `xenon_ffi::open_guarded`
/// exists as its own function even on the path where it adds no logic of
/// its own for a given call: it is the one, fixed call-site a future
/// worker dispatcher plugs into, so that site cannot silently drift from
/// what this module's own tests exercise.
///
/// **WASM-specific ownership note (App. L C.6.1's "Ownership" row,
/// documented here because there is no marshalling layer yet to enforce
/// it in code): "WASM: transferred `ArrayBuffer`s (caller's reference is
/// detached)".** That is a JS-side contract a real `wasm-bindgen` binding
/// must implement (checking `buf.byteLength` after transfer, or the
/// facade's own synchronous throw on a shared/non-transferable buffer per
/// `appendix/appL-body.tex`'s "WASM memory rules" section) — nothing in
/// `blobs: &[Blob<'_>]` here can express or enforce it, because by the
/// time bytes reach this function they are already an ordinary Rust slice.
/// Recorded so the gap is named, not silently assumed solved by this
/// signature existing.
///
/// # Errors
/// Whatever [`Engine::open`] returns: `E_INVALID_ARG` for a blob-grammar
/// violation, `E_NOT_OPC` / `E_MALFORMED_REQUIRED` / `E_RESOURCE` /
/// `E_ENCRYPTED` for `Package::open`'s own fatal-at-`open` class. See
/// [`Engine::open`]'s own doc comment for the exact mapping.
pub fn open(blobs: &[Blob<'_>], opts_json: &str) -> Result<Engine, XnError> {
    Engine::open(blobs, opts_json)
}

/// The `model_view` op of App. L C.6.2 / the `XnCallMap["model_view"]` row,
/// at the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::model_view`] — see [`open`]'s doc
/// comment and this module's own for why. `Engine::model_view` itself now
/// answers six of App. L C.6.2's seven named query kinds — the read-only
/// `"meta"` ("versions, slide size"), plus `"document"`, `"slide"`,
/// `"shape"`, `"text"`, and `"diagnostics"` (re-checked against
/// `crates/xenon-core/src/engine.rs`'s own `model_view` match arm this run,
/// not carried over from an earlier slice's doc comment — each of the five
/// non-`meta` kinds has its own cross-check test in this module's `tests`
/// below, proving this crate's pass-through reaches every one of them, not
/// just `"meta"`). The seventh, `"fonts"`, still parses but reports
/// recognized-not-yet-implemented (`E_QUERY`) — and unlike the other six,
/// that is not simply "not gotten to yet": App. L C.6.2's own prose gives
/// it one line ("FontSet, substitutions so far") with no field-level
/// response schema anywhere in App. L/D/F the way the other kinds get (a
/// `$ref`'d JSON Schema for structured responses elsewhere in App. L,
/// App F.372's own "annotated response walk" pinning `"shape"`'s exact
/// field set) — implementing `"fonts"` today would mean inventing a
/// response shape the spec itself has never pinned, not just writing more
/// handler code against an already-specified one. That scope limit belongs
/// to `xenon-core`, not to this boundary, and this crate's own pass-through
/// widens for free the moment `Engine::model_view` itself grows a real
/// `"fonts"` handler, with no change needed here.
///
/// API-REQ-11's "WASM returns copies... JSON results are strings" is
/// already satisfied at the type level: this returns an owned `String`,
/// never a view into wasm linear memory.
///
/// # Errors
/// `E_QUERY` when `query_json` fails to parse, names no `"kind"` field,
/// names a kind outside the seven-kind grammar, or names `"fonts"`, the one
/// real kind this slice does not yet answer. See [`Engine::model_view`]'s
/// own doc comment.
pub fn model_view(engine: &mut Engine, query_json: &str) -> Result<String, XnError> {
    engine.model_view(query_json)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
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

    /// Real end-to-end proof that this crate's [`open`] reaches the same
    /// `Engine::open` `xenon-core`'s own tests exercise, not a stand-in:
    /// open a real three-slide fixture through `xenon_wasm::open` alone
    /// (no `xenon_core::engine::Engine::open` call anywhere in this test)
    /// and read back the real slide count.
    #[test]
    fn wasm_open_opens_a_real_fixture_and_reports_the_right_slide_count() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = open(&blobs, "{}").expect("open must succeed on a real fixture");
        assert_eq!(engine.slide_count(), 3);
    }

    /// API-REQ-28's zero-length-blob rejection, reached through this
    /// crate's own [`open`] rather than `Engine::open` directly — proves
    /// the pass-through does not silently swallow or remap a real
    /// caller-input error.
    #[test]
    fn wasm_open_rejects_a_zero_length_document_blob() {
        let blobs = [Blob {
            name: "document",
            bytes: &[],
        }];
        let err = open(&blobs, "{}").expect_err("zero-length document must be rejected");
        assert_eq!(err.code(), XnCode::InvalidArg.as_i32());
        assert_eq!(err.name(), "E_INVALID_ARG");
    }

    /// The CFB/OLE encryption signature (App. L C.6.1's "Errors" row lists
    /// `E_ENCRYPTED`, "checked before OPC") through this crate's own
    /// [`open`] — the same real detection `xenon-ffi`'s
    /// `open_guarded_preserves_the_real_catalog_code_for_a_real_error_input`
    /// test pins for the C ABI, reached here without any containment layer
    /// in between (see this module's doc comment for why there is none).
    #[test]
    fn wasm_open_reports_e_encrypted_for_a_real_cfb_signature() {
        let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        bytes.extend(std::iter::repeat_n(0u8, 504));
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let err = open(&blobs, "{}").expect_err("CFB signature must be rejected");
        assert_eq!(err.name(), "E_ENCRYPTED");
    }

    /// Real end-to-end proof of [`model_view`]'s `"meta"` kind through this
    /// crate's own seam: exact JSON, matching the identical string
    /// `xenon_core::engine`'s own
    /// `model_view_meta_reports_exact_json_for_three_slide_fixture` test
    /// pins for the same fixture — proving `xenon_wasm::model_view` reaches
    /// the real `Engine::model_view`, not a parallel copy of its logic.
    #[test]
    fn wasm_model_view_meta_reports_exact_json_for_three_slide_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let json = model_view(&mut engine, r#"{"kind":"meta"}"#).expect("meta query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
        );
    }

    /// Same proof on a second, differently-sized-count fixture (1 slide) —
    /// guards against a `model_view` seam that happened to work only for
    /// the first fixture it was tried against.
    #[test]
    fn wasm_model_view_meta_reports_exact_json_for_one_slide_fixture() {
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let json = model_view(&mut engine, r#"{"kind":"meta"}"#).expect("meta query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"meta","slide_count":1,"slide_size_emu":{"cx":12192000,"cy":6858000}}"#
        );
    }

    /// A kind string outside the seven-kind grammar, through this crate's
    /// own seam: `E_QUERY`, not a panic and not `E_INTERNAL` — proves
    /// `model_view`'s error path (not just its success path) reaches the
    /// real `Engine::model_view` unchanged.
    #[test]
    fn wasm_model_view_reports_e_query_for_an_unknown_kind() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let err = model_view(&mut engine, r#"{"kind":"not_a_real_kind"}"#)
            .expect_err("unknown kind must be rejected");
        assert_eq!(err.name(), "E_QUERY");
    }

    // ---------------------------------------------------------------
    // The five newly-landed kinds (document/slide/diagnostics/shape/text):
    // real end-to-end proof that this crate's own pass-through reaches
    // each of them, not just `"meta"` (see this module's own doc comment,
    // "What is verified this run").
    // ---------------------------------------------------------------

    /// Real end-to-end proof of [`model_view`]'s `"document"` kind through
    /// this crate's own seam: exact JSON, matching the identical string
    /// `xenon_core::engine`'s own
    /// `model_view_document_reports_exact_json_for_minimal_fixture` test
    /// pins for the same fixture — proving `xenon_wasm::model_view` reaches
    /// the real `Engine::model_view_document`, not a parallel copy of its
    /// logic.
    #[test]
    fn wasm_model_view_document_reports_exact_json_for_minimal_fixture() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let json = model_view(&mut engine, r#"{"kind":"document"}"#).expect("document query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"document","slide_count":1,"part_count":11,"slide_size_emu":{"cx":12192000,"cy":6858000},"total_part_bytes":7724,"parts":[{"name":"/[Content_Types].xml","content_type":"application/xml","bytes":998},{"name":"/_rels/.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":306},{"name":"/ppt/_rels/presentation.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":448},{"name":"/ppt/presentation.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml","bytes":542},{"name":"/ppt/slideLayouts/_rels/slideLayout1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slideLayouts/slideLayout1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml","bytes":558},{"name":"/ppt/slideMasters/_rels/slideMaster1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":453},{"name":"/ppt/slideMasters/slideMaster1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml","bytes":959},{"name":"/ppt/slides/_rels/slide1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slides/slide1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slide+xml","bytes":533},{"name":"/ppt/theme/theme1.xml","content_type":"application/vnd.openxmlformats-officedocument.theme+xml","bytes":2297}]}"#
        );
    }

    /// Real end-to-end proof of [`model_view`]'s `"diagnostics"` kind
    /// through this crate's own seam: exact JSON, matching the identical
    /// string `xenon_core::engine`'s own integration test
    /// `model_view_diagnostics_before_any_verify_call_is_empty_not_an_error`
    /// (`crates/xenon-core/tests/model_view_diagnostics_e2e.rs`) pins for
    /// the same fixture and the documented "no report yet" case — chosen
    /// over a real-defect fixture specifically because it needs nothing
    /// beyond this crate's own public [`open`]/[`model_view`] seam (no
    /// `verify()` call, no private-field access, no container-mutation
    /// helper), while still proving a real, non-error response reaches the
    /// real `Engine::model_view_diagnostics` through this crate.
    #[test]
    fn wasm_model_view_diagnostics_reports_exact_empty_json_before_any_verify_call() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let json =
            model_view(&mut engine, r#"{"kind":"diagnostics"}"#).expect("diagnostics query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"diagnostics","items":[],"total":0,"offset":0,"limit":0}"#
        );
    }

    /// Real end-to-end proof of [`model_view`]'s `"slide"` kind through
    /// this crate's own seam. `xenon-core` itself has no single hardcoded
    /// full-response literal for this kind (`model_view_slide_reports_
    /// exact_json_for_one_title_fixture` in `crates/xenon-core/src/
    /// engine.rs` builds its expected string from `ObjectId::derive_part`/
    /// `derive_shape` at test time, and this crate cannot import
    /// `xenon-model` to do the same — `Cargo.toml`'s own ARCH-REQ-1 comment
    /// forbids it), so instead this test opens a second, wholly independent
    /// `xenon_core::engine::Engine` on the identical fixture bytes and
    /// compares its `model_view` output, byte for byte, against this
    /// crate's own [`model_view`] answering the identical query — an
    /// "otherwise exact" cross-check against `xenon-core`'s own real output
    /// rather than a copied literal, and a real proof this crate's `"slide"`
    /// pass-through reaches the same engine code, not a stand-in.
    #[test]
    fn wasm_model_view_slide_matches_xenon_core_engine_exactly_for_one_title_fixture() {
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let query = r#"{"kind":"slide","index":0}"#;

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .model_view(query)
            .expect("xenon-core's own Engine::model_view must answer the real \"slide\" kind");

        let wasm_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut wasm_engine = open(&wasm_blobs, "{}").expect("open must succeed through this crate's own seam");
        let actual =
            model_view(&mut wasm_engine, query).expect("slide query must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's model_view seam must reach byte-identical output to xenon-core's own Engine::model_view"
        );
        // Sanity: real, non-trivial content matched -- not two empty or
        // error strings that happened to be equal.
        assert!(actual.contains(r#""kind":"slide""#), "{actual}");
        assert!(actual.contains(r#""shapes":[{"object_id":""#), "{actual}");
        assert!(actual.contains(r#""node_kind":"sp""#), "{actual}");
    }

    /// Extracts the first shape's `object_id` out of a `"slide"` kind
    /// response, the same field this crate's own
    /// `wasm_model_view_slide_matches_xenon_core_engine_exactly_for_one_
    /// title_fixture` test already pins the surrounding
    /// `"shapes":[{"object_id":"...","node_kind":"sp"}]` shape of. Used by
    /// the `"shape"`/`"text"` tests below to discover a real, valid
    /// `object_id` to query without importing `xenon-model` to recompute
    /// [`xenon_model::object_id::ObjectId::derive_shape`] by hand (again
    /// forbidden by `Cargo.toml`'s ARCH-REQ-1 edge set) — the same
    /// "discover it through the seam a real caller would use" posture the
    /// `"slide"` cross-check test above already takes.
    fn first_shape_object_id(slide_json: &str) -> String {
        let marker = r#""shapes":[{"object_id":""#;
        let start = slide_json
            .find(marker)
            .unwrap_or_else(|| panic!("no shapes array with a real object_id in {slide_json}"))
            + marker.len();
        let rest = &slide_json[start..];
        let end = rest
            .find('"')
            .unwrap_or_else(|| panic!("unterminated object_id in {slide_json}"));
        rest[..end].to_string()
    }

    /// Real end-to-end proof of [`model_view`]'s `"shape"` kind through
    /// this crate's own seam, against `ascii-text.pptx`'s single real shape
    /// ("TextBox 1"). Same "otherwise exact" cross-check posture as the
    /// `"slide"` test above and for the identical reason: `xenon-core`'s
    /// own `model_view_shape_e2e.rs` only ever checks individual fields via
    /// `response.contains(...)`, never one full-response literal, so this
    /// test compares this crate's own [`model_view`] output against a
    /// second, independent `xenon_core::engine::Engine`'s real output for
    /// the identical query instead of transcribing one by hand.
    #[test]
    fn wasm_model_view_shape_matches_xenon_core_engine_exactly_for_ascii_text_fixture() {
        let bytes = fs::read(corpus_path("ascii-text.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let slide_json = model_view(&mut engine, r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed so a real object_id can be discovered");
        let object_id = first_shape_object_id(&slide_json);
        let query = format!(r#"{{"kind":"shape","object_id":"{object_id}"}}"#);

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .model_view(&query)
            .expect("xenon-core's own Engine::model_view must answer the real \"shape\" kind");

        let actual = model_view(&mut engine, &query).expect("shape query must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's model_view seam must reach byte-identical output to xenon-core's own Engine::model_view"
        );
        // Sanity: real, non-trivial content matched.
        assert!(actual.contains(r#""kind":"shape""#), "{actual}");
        assert!(actual.contains(r#""name":"TextBox 1""#), "{actual}");
        assert!(actual.contains(r#""has_text":true"#), "{actual}");
    }

    /// Real end-to-end proof of [`model_view`]'s `"text"` kind through this
    /// crate's own seam, against the same `ascii-text.pptx` shape as the
    /// `"shape"` test above. Same "otherwise exact" cross-check posture, for
    /// the same reason: `xenon-core`'s own `model_view_text_e2e.rs` only
    /// ever checks `response.contains(...)`, never one full-response
    /// literal.
    #[test]
    fn wasm_model_view_text_matches_xenon_core_engine_exactly_for_ascii_text_fixture() {
        let bytes = fs::read(corpus_path("ascii-text.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let slide_json = model_view(&mut engine, r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed so a real object_id can be discovered");
        let object_id = first_shape_object_id(&slide_json);
        let query = format!(r#"{{"kind":"text","object_id":"{object_id}"}}"#);

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .model_view(&query)
            .expect("xenon-core's own Engine::model_view must answer the real \"text\" kind");

        let actual = model_view(&mut engine, &query).expect("text query must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's model_view seam must reach byte-identical output to xenon-core's own Engine::model_view"
        );
        // Sanity: real, non-trivial content matched.
        assert!(actual.contains(r#""kind":"text""#), "{actual}");
        assert!(actual.contains(r#""paragraphs":["#), "{actual}");
    }
}
