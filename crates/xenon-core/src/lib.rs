//! xenon-core: SPEC-07 Engine composition root.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! Landed so far (raster v0 slice): [`render::render_slide_png`], the
//! first end-to-end wiring of the rendering pipeline. Given real `.pptx`
//! bytes and a part name, it drives `xenon-model`'s package/lift,
//! `xenon-layout`'s geometry resolution, and `xenon-raster`'s scene graph
//! and tiny-skia backend, producing PNG bytes under App K B.10's pinned
//! encoder settings. [`render::render_slide_png_with_chain`] is the same
//! pipeline with placeholder position/size inheritance: it navigates the
//! IO-A1 rels graph to find and lift the slide's slideLayout/slideMaster,
//! then drives `xenon-layout::scene::resolve_scene_with_chain` instead of
//! the simple, chain-blind path. This is deliberately narrow plumbing for
//! this iteration's vertical slice, not SPEC-07's real public API
//! (handles, transactions, the frozen error catalog, `xn_render_png`'s
//! FFI shape) — that is its own future ticket.
//!
//! **First slice of that future ticket, this run**: [`error`] is the
//! single frozen-catalog cross-boundary mapping site (API-REQ-25/27) that
//! `xenon_opc::container::ContainerError`'s and `xenon_model::package::
//! PackageError`'s own doc comments already point to; [`engine`] is the
//! start of the real `Engine` facade (`Engine::open`/`Engine::
//! slide_count` only so far — every other method in SPEC-07's "Rust
//! surface listing" section remains unimplemented). Per `crates/xenon-
//! core/tests/layer_check.rs`'s ARCH-REQ-1 edges, `xenon-ffi`/`xenon-
//! wasm`/`xenon-cli` may only depend on this crate, never on `xenon-
//! model`/`xenon-opc` directly, so the real `Engine` has to live here
//! (module M6's "one core"), not in any binding crate.
//!
//! **Second slice (this run, round 2)**: [`model_view`] gives
//! `Engine::model_view` its first real query kind, `"meta"` (API-REQ-4/5)
//! — a hand-rolled JSON query parser (still no `serde_json` in this
//! workspace) plus a hand-rolled JSON response, following the exact same
//! no-dependency posture [`error`]'s own record-building already
//! established. See [`model_view`]'s module doc comment for the parser's
//! scope and for why the other five named query kinds (`document`,
//! `slide`, `shape`, `text`, `diagnostics`, `fonts`) parse but are not yet
//! answered.
//!
//! **Third slice (this run): cancellation.** [`cancel`] implements
//! API-REQ-24's epoch model — [`cancel::CancelHandle`] (SPEC-07's Rust
//! surface listing calls it "the only `Sync` piece") and the
//! [`cancel::CancelToken`] snapshot a long-running operation polls — and
//! [`engine::Engine::cancel_handle`] hands one out. It is wired into
//! exactly one real long-running operation,
//! [`render::render_all_slides_cancellable`] (the whole-deck render behind
//! SPEC-11's `xenon render --all`), which polls once per slide boundary
//! and returns the catalog's `E_CANCELLED` instead of finishing the deck.
//! [`cancel`]'s own module doc comment states precisely what that slice
//! does *not* cover (the spec's finer per-part/per-paragraph/per-shape
//! poll points, its 50 ms inter-poll bound, and the whole FFI slot
//! registry).
#![forbid(unsafe_code)]

pub mod bundle;
/// SPEC-07 API-REQ-24's cancellation epoch: the workspace's only
/// cancellation primitive. See the module doc comment for why it is a
/// counter rather than a flag, and for this slice's exact wiring scope.
pub mod cancel;
/// SPEC-03 IO-A4's container-level zero-silent-loss detector, wired into
/// its first real (non-test) call site: see the module's own doc comment
/// for the full account of what round 2 left standalone and what this
/// wiring adds.
pub mod container_loss;
pub mod engine;
pub mod error;
pub mod fonts;
pub mod image;
pub mod inspect;
pub(crate) mod model_view;
pub mod obs;
pub mod open;
pub mod pdf;
pub mod presentation;
pub mod render;
pub mod shape_kind;
pub mod text;
pub mod theme;
/// SPEC-06's first production `verify()` entry point: see the module's
/// own doc comment for exactly what real-file wiring lands here and what
/// (most of the taxonomy, all three oracles) honestly still does not.
pub mod verify;
