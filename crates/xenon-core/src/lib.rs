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
//! **Third slice (this run): cancellation.** [`cancel`] is API-REQ-24's
//! epoch model — the workspace's first cancellation primitive of any kind
//! — wired into the two deck-wide, per-part loops this crate owns
//! ([`render::render_all_slides`], [`verify::verify_document`]) and reached
//! from the public surface through [`engine::Engine::cancel_handle`] plus
//! [`engine::Engine::verify`] (the Rust surface listing's own `verify`,
//! landing this run so `cancel_handle` has a real engine-level operation to
//! cancel rather than a handle nothing polls). See [`cancel`]'s own doc
//! comment for the poll points that are honestly *not* covered yet.
#![forbid(unsafe_code)]

pub mod bundle;
/// SPEC-07 API-REQ-24's cancellation primitive (the epoch model) and the
/// operation-side token every deck-wide loop in this crate now polls — see
/// the module's own doc comment for what is wired to it and what honestly
/// is not.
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
