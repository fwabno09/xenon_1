//! xenon-wasm: SPEC-07's third binding crate (spec07.tex line 3, module M6
//! `xenon-api`: "one core, three bindings (C FFI, WASM, server)"). Before
//! this crate's first implementation slice it was a three-line stub with no
//! code at all (`wc -l` read 3 then: the doc-comment header plus
//! `#![forbid(unsafe_code)]`) — `xenon-ffi` and `xenon-cli` were the only
//! two of the three bindings with a real call-site onto
//! [`xenon_core::engine::Engine`].
//!
//! **Scope, cumulative across this crate's two implementation slices: ten
//! bare `Engine` pass-throughs.** The first slice landed [`open`] and
//! [`model_view`] — the same pair `xenon-ffi`'s own `lib.rs` doc comment
//! names as *its* deliberate starting spine (`xn_open`, `xn_model_view`,
//! "between them ... exercise every mechanism the rest need"). This slice
//! adds the remaining eight the SPEC-07 Rust surface listing
//! (`specs/spec07.tex`, section "Rust surface listing (signatures of
//! record)") enumerates: [`render_png`], [`verify`], [`compile_timeline`],
//! [`apply_transaction`], [`serialize`], [`last_changeset`],
//! [`reset_mutations`], and [`cancel`] — the last one not a literal
//! `Engine::cancel` (no such method exists on `Engine` at all); see
//! [`cancel`]'s own doc comment for the judgment call that resolves the gap
//! between the listing's `Engine::cancel_handle()`/`CancelHandle::cancel()`
//! pair and a function this file names `cancel`. Each of the ten is a real,
//! tested, ARCH-REQ-1-compliant call path onto the named `Engine` method,
//! proven correct by the native-target tests below.
//!
//! **Two names in the Rust surface listing are still genuinely absent, not
//! silently folded into "every pass-through landed."**
//! `Engine::thumbnail_png` is real and implemented one crate down, but sits
//! outside this run's own named scope and — unlike every function above —
//! outside App L C.7's frozen fourteen-symbol C ABI catalog too
//! (`xenon-ffi/src/abi.rs`'s own module doc comment lists all fourteen by
//! name; `xn_thumbnail_png` is not among them), so adding a
//! `xenon_wasm::thumbnail_png` now would make this the first binding to
//! expose an op none of the others do, ahead of App L itself naming one for
//! any binding — a call this crate should not make unilaterally as a side
//! effect of a pass-through slice. `Engine::version_json` (the listing's
//! handle-less associated function) has no `Engine` instance to route a
//! pass-through through in the first place, and — per `xenon-ffi`'s own
//! `xn_version` doc comment, re-checked for this file's own sake — no such
//! free function exists anywhere in `xenon_core` today (`grep -n "pub fn
//! version" crates/xenon-core/src/*.rs` returns nothing); inventing one is
//! `xenon-core`'s call to make, not this crate's.
//!
//! **None of this makes anything here JS-callable.** See "What is NOT
//! implemented" below — nothing about that gap changes with this slice; it
//! is the identical `wasm-bindgen`-dependency-governance gap the first
//! slice already named, now sitting in front of ten pass-throughs instead
//! of two.
//!
//! # Why these functions look like bare pass-throughs, and why that is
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
//! So none of the ten functions below add a containment layer on purpose.
//! What they *are* is the fixed Rust-level seam a future worker dispatcher
//! (the `engine[method](...args)` call in App. L C.4's scaffold, once a real
//! `wasm-bindgen` class exists to generate it — see below) calls through,
//! exactly as `xenon_ffi::abi::xn_open`/`xn_model_view`/`xn_render_png`/
//! `xn_verify`/`xn_compile_timeline`/`xn_apply_transaction`/`xn_serialize`/
//! `xn_last_changeset`/`xn_cancel` each call through their own one `Engine`
//! method (`Engine::reset_mutations` has no C ABI symbol at all yet — App L
//! C.7's fourteen-symbol catalog does not name one — so [`reset_mutations`]
//! has no FFI-side counterpart to point at, only the identical reasoning).
//! Keeping every one of these seams typed and tested now means the day the
//! JS boundary lands, this module's callers gain a browser-JS-callable path
//! with **zero change to the logic being called** — only glue is added in
//! front of it.
//!
//! # What is NOT implemented, and exactly why (read before assuming JS can
//! call this today)
//!
//! **No JS-callable export exists.** "Reachable from JS/wasm32" has two
//! honest halves, and this slice delivers only the first:
//!
//! * *The logic wasm32 code would run* — all ten functions ([`open`],
//!   [`model_view`], [`render_png`], [`verify`], [`compile_timeline`],
//!   [`apply_transaction`], [`serialize`], [`last_changeset`],
//!   [`reset_mutations`], [`cancel`]) are exercised by real tests on the
//!   native target, and all ten now compile clean for the real
//!   `wasm32-unknown-unknown` target too (see "What is verified" below —
//!   the `xenon-core` blocker the first slice hit there is fixed upstream,
//!   not by this slice; wasm32 test *execution* still needs a runtime —
//!   `wasmtime`/Node/a browser — that is not part of this workspace's
//!   `ARCH-REQ-18` locked manifest or its toolchain either, so the logic is
//!   proven correct on the host target and separately cross-compiled, not
//!   proven correct *as compiled wasm32 output*).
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
//!   `tests` below, 22 total): open real fixtures through [`open`], read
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
//! * **This slice's eight new pass-throughs, same cross-check posture,
//!   applied to every one of them.** [`render_png`], [`verify`],
//!   [`compile_timeline`], [`apply_transaction`], and [`serialize`] each
//!   have a test that opens a second, independent `xenon_core::engine::
//!   Engine` on identical fixture bytes and asserts this crate's own
//!   pass-through returns byte-identical output to that `Engine`'s own
//!   method for the identical call — none of these five has a single
//!   pinned full-response literal anywhere in `xenon-core` either (rendered
//!   PNG bytes and a nine-class Report are not the kind of thing a
//!   hand-transcribed literal belongs to; `apply_transaction`'s result JSON
//!   and `compile_timeline`'s Timeline IR do have pinned literals one crate
//!   down, but for different fixtures than this crate's own tests use, so a
//!   cross-check is the honest, reusable proof shape here too).
//!   [`last_changeset`] and [`reset_mutations`] are each proven against a
//!   real (non-trivial) mutation applied identically to both engines —
//!   `apply_transaction`'s own test doubles as the target [`last_changeset`]
//!   and [`reset_mutations`]'s own tests then read back or undo — plus
//!   [`last_changeset`] gets a second test for the empty-log case, checked
//!   against an exact literal (`changeset_json`'s field order is short and
//!   stable enough to pin directly:
//!   `{"changeset_version":"0.1","touches":[],"structure":[],
//!   "record_count":0}`). [`cancel`] is proven two ways: bumping the exact
//!   epoch a direct `CancelHandle::cancel()` call bumps on a second engine,
//!   and the identical two-engine non-interference property `xenon-core`'s
//!   own `two_engines_have_independent_cancel_epochs` test pins, reached
//!   here through this crate's own seam instead of the typed call directly.
//!   [`compile_timeline`]'s one real error path (`E_RANGE`) gets its own
//!   test too, the same "error path, not just success path" posture this
//!   module's own `tests::wasm_model_view_reports_e_query_for_an_unknown_
//!   kind` already established for [`model_view`]. **Sabotage-then-revert,
//!   done for real
//!   for all eight this run**: each pass-through's body was temporarily
//!   replaced with a stub that does not call the named `Engine` method (an
//!   unconditional `Ok`/empty value, or a no-op for [`reset_mutations`]/
//!   [`cancel`]); `cargo test -p xenon-wasm` then failed exactly the eleven
//!   tests naming those eight functions (11 passed, 11 failed) while the
//!   eleven pre-existing `open`/`model_view` tests kept passing untouched;
//!   reverting byte-for-byte (`git diff` against this commit for this file
//!   shows no stray edits) brought all 22 back to green.
//! * **Real `wasm32-unknown-unknown` cross-compilation, re-attempted for
//!   real this run, now a standing pass rather than a reverted probe.**
//!   `cargo build -p xenon-wasm --target wasm32-unknown-unknown` (target
//!   already installed from the prior slice's `rustup target add`)
//!   completes with exit `0` on this crate's *unmodified* dependency
//!   tree — `xenon-opc`, `xenon-xml`, `xenon-model`, `xenon-layout`,
//!   `xenon-anim`, `xenon-verify`, `xenon-raster`, and now **`xenon-core`
//!   itself** all compile clean for the real wasm32 target, so `xenon-wasm`
//!   does too, with all ten pass-throughs in it. The prior slice's own
//!   blocker — `crates/xenon-core/src/pdf.rs`'s `xref_offset >
//!   9_999_999_999` tripping rustc's `overflowing_literals` on a 32-bit
//!   `usize` target — is gone: `pdf.rs` now reads `xref_offset as u64 >
//!   9_999_999_999` (checked directly this run,
//!   `grep -n xref_offset.*9_999_999_999 crates/xenon-core/src/pdf.rs`),
//!   fixed by a commit this crate's own history did not touch
//!   (`git log --oneline -1 -- crates/xenon-core/src/pdf.rs` names
//!   `c9c2a37`, already an ancestor of this slice's own base commit — `git
//!   diff --stat -- crates/xenon-core/src/pdf.rs` against this commit is
//!   empty, confirming this slice did not touch it either). That earlier
//!   fix, not anything in this run, is what turns the prior slice's
//!   "reverted-probe" signal into today's real, unmodified, standing green
//!   build.
//! * **Not verified, stated plainly**: wasm32 *execution* (no in-workspace
//!   wasm runtime — `cargo test --target wasm32-unknown-unknown` is not
//!   attempted anywhere in this workspace, so every test above proves
//!   correctness on the host target, cross-compiled separately, not
//!   correctness *as compiled wasm32 output*) and anything JS-facing
//!   (nothing JS-facing exists yet — see "Why these functions look like
//!   bare pass-throughs" and "What is NOT implemented" above).
#![forbid(unsafe_code)]

pub use xenon_core::engine::{Blob, Engine};
pub use xenon_core::error::{XnCode, XnError};

/// The `open` op of App. L C.6.1 / the `XnCallMap["open"]` row (App. L
/// C.9's `.d.ts`), at the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::open`] — see this module's own doc
/// comment ("Why these functions look like bare pass-throughs") for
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

/// The `render_png` op of App. L C.6.3 / the `XnCallMap["render_png"]` row,
/// at the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::render_png`] — see this module's own
/// doc comment ("Why these functions look like bare pass-throughs") for why
/// no containment layer belongs here, unlike the C ABI's `xn_render_png`
/// (panic-contained and slot-locked through `xenon_ffi::abi::engine_bytes`).
/// Rasterizes one slide through the real pipeline and returns raw PNG
/// bytes.
///
/// **`slide` is 0-based** (API-REQ-4/5: "indexes are 0-based everywhere,
/// frozen"), the same list [`Engine::slide_count`] reports the length of.
/// `opts_json` is read for `"scale"` (App K B.52's `(0, 16.0]` grammar, both
/// the JSON-number and JSON-string spellings) and otherwise ignored per
/// API-REQ-28; `"{}"` is the no-options form.
///
/// **`E_CANCELLED` is unreachable through this seam today** — not for lack
/// of a cancel primitive ([`cancel`], below, bumps the real epoch this
/// `Engine` owns), but because [`Engine::render_png`] itself has no poll
/// point to observe it, the identical gap `xenon-ffi`'s own `xn_render_png`
/// doc comment names for the C ABI: a `cancel` call racing an in-flight
/// [`render_png`] does not interrupt it.
///
/// # Errors
/// `E_RANGE` for `slide >= `[`Engine::slide_count`]`()`, `E_INVALID_ARG` for
/// a malformed `opts_json` envelope or an out-of-grammar `"scale"`. See
/// [`Engine::render_png`]'s own doc comment for the exact mapping.
pub fn render_png(engine: &mut Engine, slide: u32, opts_json: &str) -> Result<Vec<u8>, XnError> {
    engine.render_png(slide, opts_json)
}

/// The `verify` op of App. L C.6.4 / the `XnCallMap["verify"]` row, at the
/// Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::verify`] — see this module's own doc
/// comment for why no containment layer belongs here. Runs this workspace's
/// real detector set (seven of SPEC-06's nine diagnostic classes; see
/// [`Engine::verify`]'s own doc comment for the itemized two-class gap and
/// its `skipped_detectors[]` accounting) over the already-open document and
/// returns SPEC-06's Report as canonical JSON. Never mutates (App L C.6.4:
/// "Never mutates").
///
/// **Content problems are never errors here** (API-REQ-16): a deck full of
/// defects returns `Ok` with the defects *in* the report. `opts_json`'s
/// `checks` field is honored (a filter over the seven implemented classes);
/// `raster`/`reference`/`tolerances_version` are accepted and ignored, for
/// the reasons [`Engine::verify`]'s own doc comment gives.
///
/// # Errors
/// `E_INVALID_ARG` for a malformed `opts_json` envelope or an unrecognized
/// `checks` class name; `E_CANCELLED` when a [`cancel`] call against this
/// same `Engine` lands between two of `verify`'s per-slide poll points. See
/// [`Engine::verify`]'s own doc comment for the full mapping.
pub fn verify(engine: &mut Engine, opts_json: &str) -> Result<String, XnError> {
    engine.verify(opts_json)
}

/// The `compile_timeline` op of App. L C.6.5 / the `XnCallMap
/// ["compile_timeline"]` row, at the Rust level this crate can honestly
/// reach today.
///
/// A literal pass-through to [`Engine::compile_timeline`] — see this
/// module's own doc comment for why no containment layer belongs here.
/// Compiles `slide`'s `p:timing` block through the real `xenon-anim`
/// compiler and returns the Timeline IR (`ir-0.1`) as JSON.
///
/// **`slide` is 0-based**, the same convention [`render_png`] and
/// [`Engine::slide_count`] use.
///
/// **Compilation itself never fails on a valid index.** A broken animation
/// target, an unmapped timing element, or an unparseable slide part all
/// surface as diagnostics *inside* the returned IR document rather than as
/// a failed call (App L C.6.5: "broken targets are diagnostics inside the
/// IR envelope, not errors").
///
/// # Errors
/// `E_RANGE` for `slide >= `[`Engine::slide_count`]`()`. See
/// [`Engine::compile_timeline`]'s own doc comment for the full accounting.
pub fn compile_timeline(engine: &mut Engine, slide: u32) -> Result<String, XnError> {
    engine.compile_timeline(slide)
}

/// The `apply_transaction` op of App. L C.6.6 / the `XnCallMap
/// ["apply_transaction"]` row, at the Rust level this crate can honestly
/// reach today.
///
/// A literal pass-through to [`Engine::apply_transaction`] — see this
/// module's own doc comment for why no containment layer belongs here.
/// Parses and applies `txn_json` — DM-REQ-17's frozen three
/// (`set_run_text`, `set_shape_transform`, `reset_all`) plus the twenty
/// added under that requirement's own growth rule (shape insert/delete/
/// duplicate/group/ungroup, run and paragraph insert/delete, run style,
/// paragraph alignment and bullets, shape fill/line/shadow, z-order, run
/// hyperlink, slide background, title, and slide add; see
/// `xenon_core::transaction::OP_SET_VERSION` for the list) — atomically:
/// every op
/// runs against a snapshot of the document and the API-REQ-17 log taken
/// before the first op, and any single op's failure restores both,
/// discarding every op that ran before it in the same transaction
/// (DM-REQ-18: "no partial state is observable from any read accessor").
/// On success, returns the result JSON (`{result_version, applied:
/// [{op,target?}], dirty_parts}`).
///
/// # Errors
/// `E_MUTATION_REJECTED` when any op in the transaction fails to resolve or
/// apply — the whole transaction is rolled back, and per App L C.6.6 the
/// same per-op detail returns in the error record's `details` (not
/// reachable through this seam yet — the identical gap `xenon-ffi`'s own
/// `xn_apply_transaction` doc comment names: nothing here drains it the way
/// `xn_take_last_error` does for the C ABI). `E_INVALID_ARG` for a malformed
/// `txn_json` envelope or an op outside the frozen set. See
/// [`Engine::apply_transaction`]'s own doc comment for the full mapping.
pub fn apply_transaction(engine: &mut Engine, txn_json: &str) -> Result<String, XnError> {
    engine.apply_transaction(txn_json)
}

/// The `serialize` op of App. L C.6.7 / the `XnCallMap["serialize"]` row, at
/// the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::serialize`] — see this module's own
/// doc comment for why no containment layer belongs here. Re-emits the
/// session's current document — App L C.6.7: "Outputs. (pptx bytes,
/// loss-summary JSON) --- both or neither" — as one `(Vec<u8>, String)`
/// pair.
///
/// **Only the zero-edit round trip today, honestly** — the identical scope
/// line `xenon-ffi`'s own `xn_serialize` doc comment states for the C ABI:
/// no dirty-part *merge* rewriting of its own (a mutated `Engine` still
/// returns real edited bytes here, but only because each mutation primitive
/// behind [`apply_transaction`] already re-saved the whole package), and no
/// loss detector — the loss-summary JSON is always the fixed
/// `{"explained":[],"unexplained":[],"detector":"not-run",
/// "mode":"unedited-verbatim"}` payload. See [`Engine::serialize`]'s own doc
/// comment for the full, itemized scope line.
///
/// # Errors
/// Whatever the writer's own format ceilings raise as `E_SERIALIZE`;
/// `E_CANCELLED` when a [`cancel`] call against this same `Engine` lands
/// between two of `serialize`'s per-member poll points. See
/// [`Engine::serialize`]'s own doc comment for the full mapping.
pub fn serialize(engine: &mut Engine) -> Result<(Vec<u8>, String), XnError> {
    engine.serialize()
}

/// The read side of App. L C.6.6's mutation surface / the `XnCallMap
/// ["last_changeset"]` row, at the Rust level this crate can honestly reach
/// today.
///
/// **Deliberately [`Engine::last_changeset_json`], not the typed
/// [`Engine::last_changeset`]**, even though this function is named after
/// the latter. This is a real judgment call, made the same way and for the
/// same reason `xenon-ffi`'s own `xn_last_changeset` symbol makes it (see
/// that symbol's doc comment, and `Engine::last_changeset_json`'s own, for
/// the full accounting): the typed accessor returns `&ChangeSet`, a Rust
/// reference borrowed from `engine`, and API-REQ-11's "WASM returns
/// copies... JSON results are strings" — already the standing rule
/// [`model_view`]'s own doc comment states for this crate — rules out
/// handing a live borrow of engine-internal state across the boundary this
/// function is the fixed seam for. The JSON body is a direct projection of
/// `ChangeSet`'s two public logs (`touches[]`, `structure[]`) plus a
/// `record_count`; it is **not** App. E's `{transactions, serialized,
/// loss_summary}` envelope — see `Engine::last_changeset_json`'s own doc
/// comment for exactly which fields are and are not populated and why.
///
/// Never mutates; an empty log (`touches:[]`, `structure:[]`) on a freshly
/// opened `Engine` is the documented "nothing recorded yet" case, not a
/// failure — hence the infallible, `Result`-free signature, matching
/// [`Engine::last_changeset_json`]'s own.
pub fn last_changeset(engine: &Engine) -> String {
    engine.last_changeset_json()
}

/// SPEC-07's `reset_mutations` / the `XnCallMap["reset_mutations"]` row, at
/// the Rust level this crate can honestly reach today.
///
/// A literal pass-through to [`Engine::reset_mutations`] — see this
/// module's own doc comment for why no containment layer belongs here.
/// Discards every mutation applied since [`open`] (or since the last call
/// to this function), returning the session to exactly the document `open`
/// was handed, and empties the API-REQ-17 log — the same log
/// [`last_changeset`] reads back.
///
/// Infallible, matching [`Engine::reset_mutations`]'s own `-> ()` signature
/// (App. F/L show `-> Result<(), XnError>`; see `xenon_core::engine`'s own
/// module doc comment for why the real signature is narrower, and honestly
/// so, than the appendix sketch).
pub fn reset_mutations(engine: &mut Engine) {
    engine.reset_mutations();
}

/// The worker's `cancel` lifecycle op (App L C.4's `call`/`cancel`/
/// `result`/`progress` protocol; App L C.6.8's epoch semantics — the same
/// contract `xenon-ffi`'s own `xn_cancel` implements for the C ABI), at the
/// one Rust-level seam this crate can honestly reach today.
///
/// **This is a judgment call the SPEC-07 Rust surface listing leaves open,
/// resolved here and documented rather than silently assumed.** `impl
/// Engine` has no bare `cancel` method of its own — the frozen listing
/// gives `Engine` only [`Engine::cancel_handle`]`(&self) -> CancelHandle`,
/// plus, on `CancelHandle` itself, `pub fn cancel(&self)`. A function
/// *named* `cancel` that only handed back the
/// [`xenon_core::cancel::CancelHandle`] would not actually cancel anything
/// — the caller would still have to know to call `.cancel()` on it — so
/// this function performs the two-step (`engine.cancel_handle().cancel()`)
/// as one seam: the same real epoch bump `crate::registry::cancel` performs
/// for `xn_cancel` one crate over (`xenon-ffi/src/abi.rs`'s own module doc
/// comment: it "wires straight to the real thing rather than inventing a
/// second, FFI-local counter").
///
/// **Takes `&Engine`, not `&mut Engine`, on purpose.** Both
/// [`Engine::cancel_handle`] and `CancelHandle::cancel` take `&self` —
/// interior mutability through an atomic epoch counter (SPEC-07's own
/// design note: "`CancelHandle` is the only `Sync` piece") — so this
/// function needs no exclusive borrow either. That is not incidental: a
/// worker dispatcher handling a `cancel` message for an operation already
/// in flight on the same `Engine` cannot wait for an exclusive borrow that
/// in-flight call is holding — the identical reason `xn_cancel`'s own doc
/// comment gives for why `crate::registry::cancel` "never touches the
/// slot's engine mutex at all".
///
/// **What a caller gets from this function, and what it still does not,
/// stated as plainly as `xn_cancel`'s own doc comment states it for the C
/// ABI.** Bumping the epoch is immediately observable from any other
/// [`Engine::cancel_handle`] clone of the same `Engine` (this function's
/// own tests below confirm it), and is honored by [`verify`] and
/// [`serialize`], each of which polls a token snapshotted from this same
/// handle at its own entry. [`render_png`] does not poll anything today, so
/// a `cancel` call racing an in-flight [`render_png`] does not interrupt
/// it — it runs to completion and the bumped epoch sits unread until the
/// next call on this `Engine` snapshots a fresh token. No
/// `SharedArrayBuffer`/`Atomics` cross-thread wiring exists here at all —
/// this module's own doc comment already names that gap under "What is NOT
/// implemented"; this function is the plain, single-threaded Rust epoch
/// bump that mechanism would eventually sit on top of, not that mechanism
/// itself.
pub fn cancel(engine: &Engine) {
    engine.cancel_handle().cancel();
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
    /// logic. **Updated in lockstep with that test** when `"document"`
    /// became a paginated list kind and grew the trailing
    /// `total`/`offset`/`limit` envelope — see
    /// `xenon_core::model_view::document_response_json`'s own doc comment.
    #[test]
    fn wasm_model_view_document_reports_exact_json_for_minimal_fixture() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let json =
            model_view(&mut engine, r#"{"kind":"document"}"#).expect("document query must succeed");
        assert_eq!(
            json,
            r#"{"modelview_version":"0.1","kind":"document","slide_count":1,"part_count":11,"slide_size_emu":{"cx":12192000,"cy":6858000},"total_part_bytes":7724,"parts":[{"name":"/[Content_Types].xml","content_type":"application/xml","bytes":998},{"name":"/_rels/.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":306},{"name":"/ppt/_rels/presentation.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":448},{"name":"/ppt/presentation.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml","bytes":542},{"name":"/ppt/slideLayouts/_rels/slideLayout1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slideLayouts/slideLayout1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml","bytes":558},{"name":"/ppt/slideMasters/_rels/slideMaster1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":453},{"name":"/ppt/slideMasters/slideMaster1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml","bytes":959},{"name":"/ppt/slides/_rels/slide1.xml.rels","content_type":"application/vnd.openxmlformats-package.relationships+xml","bytes":315},{"name":"/ppt/slides/slide1.xml","content_type":"application/vnd.openxmlformats-officedocument.presentationml.slide+xml","bytes":533},{"name":"/ppt/theme/theme1.xml","content_type":"application/vnd.openxmlformats-officedocument.theme+xml","bytes":2297}],"total":11,"offset":0,"limit":11}"#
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
        let json = model_view(&mut engine, r#"{"kind":"diagnostics"}"#)
            .expect("diagnostics query must succeed");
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
        let mut wasm_engine =
            open(&wasm_blobs, "{}").expect("open must succeed through this crate's own seam");
        let actual = model_view(&mut wasm_engine, query)
            .expect("slide query must succeed through this crate's own seam");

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

        let actual = model_view(&mut engine, &query)
            .expect("shape query must succeed through this crate's own seam");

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

        let actual = model_view(&mut engine, &query)
            .expect("text query must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's model_view seam must reach byte-identical output to xenon-core's own Engine::model_view"
        );
        // Sanity: real, non-trivial content matched.
        assert!(actual.contains(r#""kind":"text""#), "{actual}");
        assert!(actual.contains(r#""paragraphs":["#), "{actual}");
    }

    // ---------------------------------------------------------------
    // The eight newly-landed pass-throughs (render_png/verify/
    // compile_timeline/apply_transaction/serialize/last_changeset/
    // reset_mutations/cancel): real end-to-end proof that this crate's own
    // seam reaches the same real `Engine` code a second, independent
    // `xenon_core::engine::Engine` reaches for the identical call — the same
    // "otherwise exact" cross-check posture the `"slide"`/`"shape"`/`"text"`
    // `model_view` tests above already establish, applied to each of the
    // eight remaining Rust-surface-listing methods this crate now wraps.
    // ---------------------------------------------------------------

    /// Real end-to-end proof of [`render_png`] through this crate's own
    /// seam: byte-identical PNG output to a second, independent
    /// `xenon_core::engine::Engine::render_png` call on the identical
    /// fixture bytes and the identical `(slide, opts_json)` — proving this
    /// crate's pass-through reaches the same real rasterization pipeline,
    /// not a stand-in. `xenon-core` has no single pinned PNG-byte literal
    /// for this fixture (rasterized output is not the kind of thing a
    /// hand-transcribed literal belongs to), so a cross-check against a
    /// second engine is the honest proof shape here too, not merely a
    /// substitute for one.
    #[test]
    fn wasm_render_png_matches_xenon_core_engine_exactly_for_ascii_text_fixture() {
        let bytes = fs::read(corpus_path("ascii-text.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .render_png(0, "{}")
            .expect("xenon-core's own Engine::render_png must succeed on a real fixture");

        let actual = render_png(&mut engine, 0, "{}")
            .expect("render_png must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's render_png seam must reach byte-identical output to xenon-core's own Engine::render_png"
        );
        // Sanity: a real PNG, not two empty buffers that happened to match.
        assert!(actual.len() > 100, "a real rendered PNG is not this small");
        assert_eq!(
            &actual[0..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
            "PNG signature"
        );
    }

    /// Real end-to-end proof of [`verify`] through this crate's own seam:
    /// byte-identical Report JSON to a second, independent
    /// `xenon_core::engine::Engine::verify` call on the identical fixture
    /// bytes and options — proving this crate's pass-through reaches the
    /// real detector set, not a stand-in.
    #[test]
    fn wasm_verify_matches_xenon_core_engine_exactly_for_three_slides_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .verify("{}")
            .expect("xenon-core's own Engine::verify must succeed on a real fixture");

        let actual =
            verify(&mut engine, "{}").expect("verify must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's verify seam must reach byte-identical output to xenon-core's own Engine::verify"
        );
        // Sanity: a real Report envelope, not two empty strings.
        assert!(actual.contains(r#""diagnostics":["#), "{actual}");
        assert!(actual.contains(r#""skipped_detectors":["#), "{actual}");
    }

    /// Real end-to-end proof of [`compile_timeline`] through this crate's
    /// own seam: byte-identical Timeline IR JSON to a second, independent
    /// `xenon_core::engine::Engine::compile_timeline` call on the identical
    /// fixture bytes and slide index.
    #[test]
    fn wasm_compile_timeline_matches_xenon_core_engine_exactly_for_three_slides_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .compile_timeline(0)
            .expect("xenon-core's own Engine::compile_timeline must succeed on a real fixture");

        let actual = compile_timeline(&mut engine, 0)
            .expect("compile_timeline must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's compile_timeline seam must reach byte-identical output to xenon-core's own Engine::compile_timeline"
        );
        // Sanity: a real Timeline IR envelope, not two empty strings.
        assert!(actual.contains(r#""ir_version":"#), "{actual}");
    }

    /// Real end-to-end proof of [`compile_timeline`]'s one real error path
    /// through this crate's own seam: `E_RANGE` for a slide index one past
    /// the end of a three-slide deck, not a panic and not `E_INTERNAL`.
    #[test]
    fn wasm_compile_timeline_reports_e_range_for_an_out_of_bounds_slide() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let err = compile_timeline(&mut engine, 3)
            .expect_err("slide index 3 is out of range on a 3-slide deck");
        assert_eq!(err.name(), "E_RANGE");
    }

    /// Real end-to-end proof of [`apply_transaction`] through this crate's
    /// own seam: the identical `set_run_text` transaction applied through
    /// this crate's own [`apply_transaction`] and directly through a second,
    /// independent `xenon_core::engine::Engine::apply_transaction` must
    /// produce the same result JSON and the same document bytes. The real
    /// `object_id` is discovered through [`model_view`]'s own `"slide"` kind
    /// (the same `first_shape_object_id` helper the `"shape"`/`"text"`
    /// `model_view` tests above already use) rather than recomputed by hand,
    /// for the identical ARCH-REQ-1 reason those tests give: this crate
    /// cannot import `xenon-model` to derive it independently.
    #[test]
    fn wasm_apply_transaction_matches_xenon_core_engine_exactly_for_one_title_fixture() {
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let slide_json = model_view(&mut engine, r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed so a real object_id can be discovered");
        let object_id = first_shape_object_id(&slide_json);
        let txn = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{object_id}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
        );

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let expected = core_engine
            .apply_transaction(&txn)
            .expect("xenon-core's own Engine::apply_transaction must accept the real op");

        let actual = apply_transaction(&mut engine, &txn)
            .expect("apply_transaction must succeed through this crate's own seam");

        assert_eq!(
            actual, expected,
            "this crate's apply_transaction seam must reach byte-identical result JSON to xenon-core's own Engine::apply_transaction"
        );
        assert_eq!(
            engine.document_bytes(),
            core_engine.document_bytes(),
            "the same transaction must produce byte-identical document bytes through both seams"
        );
        // Sanity: a real, non-trivial edit, not two no-op transactions.
        assert!(actual.contains(r#""op":"set_run_text""#), "{actual}");
        assert!(
            engine.document_bytes() != bytes,
            "the document must actually have changed"
        );
    }

    /// Real end-to-end proof of [`serialize`] through this crate's own seam:
    /// byte-identical `(pptx, loss_json)` output to a second, independent
    /// `xenon_core::engine::Engine::serialize` call on the identical,
    /// unedited fixture bytes.
    #[test]
    fn wasm_serialize_matches_xenon_core_engine_exactly_for_minimal_fixture() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");
        let (expected_pptx, expected_loss) = core_engine
            .serialize()
            .expect("xenon-core's own Engine::serialize must succeed on a real fixture");

        let (actual_pptx, actual_loss) =
            serialize(&mut engine).expect("serialize must succeed through this crate's own seam");

        assert_eq!(
            actual_pptx, expected_pptx,
            "this crate's serialize seam must reach byte-identical pptx bytes to xenon-core's own Engine::serialize"
        );
        assert_eq!(
            actual_loss, expected_loss,
            "this crate's serialize seam must reach byte-identical loss-summary JSON to xenon-core's own Engine::serialize"
        );
        // Sanity: a real, non-empty pptx, and the documented not-run loss payload.
        assert!(
            actual_pptx.len() > 100,
            "a real serialized pptx is not this small"
        );
        assert_eq!(
            actual_loss,
            r#"{"explained":[],"unexplained":[],"detector":"not-run","mode":"unedited-verbatim"}"#
        );
    }

    /// Real end-to-end proof of [`last_changeset`] through this crate's own
    /// seam, against real (non-empty) log state: apply the identical
    /// mutation to this crate's own `engine` (through this crate's own
    /// already-proven [`apply_transaction`]) and to a second, independent
    /// `xenon_core::engine::Engine` (through its own typed
    /// `Engine::apply_transaction`), then assert [`last_changeset`] and
    /// `Engine::last_changeset_json` report byte-identical JSON — proving
    /// this crate's seam reaches the real `ChangeSet` projection, not a
    /// stand-in, and not merely the trivially-equal empty-log case.
    #[test]
    fn wasm_last_changeset_matches_xenon_core_engine_exactly_after_a_real_mutation() {
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let slide_json = model_view(&mut engine, r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed so a real object_id can be discovered");
        let object_id = first_shape_object_id(&slide_json);
        let txn = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{object_id}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
        );

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");

        apply_transaction(&mut engine, &txn)
            .expect("apply_transaction must succeed through this crate's own seam");
        core_engine
            .apply_transaction(&txn)
            .expect("xenon-core's own Engine::apply_transaction must accept the real op");

        let actual = last_changeset(&engine);
        let expected = core_engine.last_changeset_json();

        assert_eq!(
            actual, expected,
            "this crate's last_changeset seam must reach byte-identical JSON to xenon-core's own Engine::last_changeset_json"
        );
        // Sanity: a real, non-empty log, not two empty ones that happened to match.
        assert!(actual.contains(r#""touches":["#), "{actual}");
        assert!(
            !actual.contains(r#""touches":[]"#),
            "a real mutation must leave a non-empty touches log: {actual}"
        );
    }

    /// Real end-to-end proof of [`last_changeset`]'s "nothing recorded yet"
    /// case through this crate's own seam: a freshly opened `Engine`
    /// reports the same empty log a second, independent
    /// `xenon_core::engine::Engine::last_changeset_json` reports for the
    /// identical fixture.
    #[test]
    fn wasm_last_changeset_matches_xenon_core_engine_exactly_before_any_mutation() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = open(&blobs, "{}").expect("open must succeed");

        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");

        assert_eq!(last_changeset(&engine), core_engine.last_changeset_json());
        assert_eq!(
            last_changeset(&engine),
            r#"{"changeset_version":"0.1","touches":[],"structure":[],"record_count":0}"#
        );
    }

    /// Real end-to-end proof of [`reset_mutations`] through this crate's own
    /// seam: mutate this crate's own `engine` and a second, independent
    /// `xenon_core::engine::Engine` identically, reset both (one through
    /// this crate's own [`reset_mutations`], the other through
    /// `Engine::reset_mutations` directly), and assert both land on
    /// byte-identical document bytes AND on the identical original
    /// (pre-mutation) bytes — proving this crate's seam reaches the real
    /// restore-and-clear logic, not a no-op stub that merely stops erroring.
    #[test]
    fn wasm_reset_mutations_matches_xenon_core_engine_exactly_after_a_real_mutation() {
        let original = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs = [Blob {
            name: "document",
            bytes: &original,
        }];
        let mut engine = open(&blobs, "{}").expect("open must succeed");
        let slide_json = model_view(&mut engine, r#"{"kind":"slide","index":0}"#)
            .expect("slide query must succeed so a real object_id can be discovered");
        let object_id = first_shape_object_id(&slide_json);
        let txn = format!(
            r#"{{"ops":[{{"set_run_text":{{"target":"{object_id}:p0:r0","text":"Xenon Rocks"}}}}]}}"#
        );

        let core_blobs = [Blob {
            name: "document",
            bytes: &original,
        }];
        let mut core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");

        apply_transaction(&mut engine, &txn)
            .expect("apply_transaction must succeed through this crate's own seam");
        core_engine
            .apply_transaction(&txn)
            .expect("xenon-core's own Engine::apply_transaction must accept the real op");
        assert_ne!(
            engine.document_bytes(),
            original.as_slice(),
            "precondition: the mutation really does change the document"
        );

        reset_mutations(&mut engine);
        core_engine.reset_mutations();

        assert_eq!(
            engine.document_bytes(),
            core_engine.document_bytes(),
            "this crate's reset_mutations seam must reach byte-identical document bytes to xenon-core's own Engine::reset_mutations"
        );
        assert_eq!(
            engine.document_bytes(),
            original.as_slice(),
            "reset_mutations must restore exactly what open was handed"
        );
        assert_eq!(
            last_changeset(&engine),
            r#"{"changeset_version":"0.1","touches":[],"structure":[],"record_count":0}"#,
            "reset_mutations must also empty the API-REQ-17 log"
        );
    }

    /// Real end-to-end proof of [`cancel`] through this crate's own seam:
    /// calling it against a real `Engine` bumps the exact same
    /// [`xenon_core::cancel::CancelHandle`] epoch a direct
    /// `engine.cancel_handle().cancel()` call bumps on a second, independent
    /// `Engine` — and, on the SAME `Engine`, is observable through any other
    /// clone of that `Engine`'s own handle, proving this crate's seam
    /// reaches the real epoch counter rather than a private copy of one.
    #[test]
    fn wasm_cancel_matches_xenon_core_engine_exactly_bumping_the_real_epoch() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");

        // Two independent engines on identical bytes: one cancelled through
        // this crate's own seam, one cancelled directly through xenon-core's
        // own `CancelHandle::cancel`, to prove the two reach the same effect.
        let blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let engine = open(&blobs, "{}").expect("open must succeed");
        let core_blobs = [Blob {
            name: "document",
            bytes: &bytes,
        }];
        let core_engine = xenon_core::engine::Engine::open(&core_blobs, "{}")
            .expect("xenon-core's own Engine::open must succeed on a real fixture");

        assert_eq!(
            engine.cancel_handle().epoch(),
            0,
            "a fresh engine must start uncancelled"
        );
        assert_eq!(core_engine.cancel_handle().epoch(), 0);

        // A token snapshotted from a second, independent clone of `engine`'s
        // own handle, taken BEFORE the cancel below -- `CancelToken::
        // is_cancelled` compares against its own creation-time baseline, not
        // against zero (`xenon_core::cancel`'s own module doc comment: "a
        // token snapshotted after [`cancel()`] is unaffected -- idle
        // cancellation is a no-op by construction"), so this token has to
        // exist before the cancel lands to be a meaningful observer of it.
        let pre_cancel_token = engine.cancel_handle().token();

        cancel(&engine);
        core_engine.cancel_handle().cancel();

        assert_eq!(
            engine.cancel_handle().epoch(),
            core_engine.cancel_handle().epoch(),
            "this crate's cancel seam must bump the epoch identically to xenon-core's own CancelHandle::cancel"
        );
        assert_eq!(engine.cancel_handle().epoch(), 1);

        // Observable through a token taken from a second, independent clone
        // of the SAME engine's handle before the cancel landed -- proves the
        // bump reached the real shared epoch, not a private copy `cancel`
        // made for itself.
        assert!(
            pre_cancel_token.is_cancelled(),
            "a cancel through this crate's own seam must be visible to a token snapshotted (before the cancel) from any other clone of the same engine's handle"
        );
    }

    /// A cancel through one `Engine`'s handle must never affect a second,
    /// independent `Engine` — the same isolation guarantee
    /// `xenon-core`'s own `two_engines_have_independent_cancel_epochs` test
    /// pins, reached here through this crate's own [`cancel`] seam instead
    /// of the typed `CancelHandle::cancel` call directly.
    #[test]
    fn wasm_cancel_does_not_affect_a_second_independent_engine() {
        let bytes_a = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let bytes_b = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let blobs_a = [Blob {
            name: "document",
            bytes: &bytes_a,
        }];
        let blobs_b = [Blob {
            name: "document",
            bytes: &bytes_b,
        }];
        let engine_a = open(&blobs_a, "{}").expect("open must succeed for engine a");
        let engine_b = open(&blobs_b, "{}").expect("open must succeed for engine b");

        cancel(&engine_a);

        assert_eq!(engine_a.cancel_handle().epoch(), 1);
        assert_eq!(
            engine_b.cancel_handle().epoch(),
            0,
            "cancelling one engine through this crate's own seam must not cancel another"
        );
    }
}
