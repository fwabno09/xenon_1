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
//! **Third slice**: [`timeline`] gives `Engine::compile_timeline`
//! (API-REQ-18 / App L C.2) its serializer, and with it gives
//! `xenon-anim` — real, tested, and until now called from nothing but its
//! own test suite — its first production call site. It is a projection of
//! what that compiler already models, not new compilation: read
//! [`timeline`]'s own doc comment for the field-by-field account of which
//! Appendix E §3 schema fields are filled (seven) and which are absent
//! because no layer below computes them.
#![forbid(unsafe_code)]

pub mod bundle;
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
/// SPEC-07 API-REQ-18's Timeline IR serializer — the only production
/// consumer `xenon-anim` has. See the module's own doc comment for
/// exactly which Appendix E §3 fields it fills and which it cannot.
pub(crate) mod timeline;
/// SPEC-06's first production `verify()` entry point: see the module's
/// own doc comment for exactly what real-file wiring lands here and what
/// (most of the taxonomy, all three oracles) honestly still does not.
pub mod verify;
