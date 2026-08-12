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
//! start of the real `Engine` facade (`Engine::open`, `Engine::
//! slide_count`, `Engine::slide_size_emu`, and the `"meta"` slice of
//! `Engine::model_view` so far — every other method in SPEC-07's "Rust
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
//! **Third slice (this run)**: [`engine::Engine::render_png`] finally
//! routes SPEC-07's own API-REQ-1 render operation through the facade.
//! The pipeline it drives is not new — [`render::render_slide_png_with_theme`]
//! has existed and been proven for many runs — but until now only
//! `xenon-cli` called it, so `xenon-ffi`'s `xn_render_png`, `xenon-wasm`,
//! and SPEC-12's server had no route to a rendered pixel at all (ARCH-REQ-1
//! forbids them from reaching `xenon-model`/`xenon-layout`/`xenon-raster`
//! themselves). [`render_opts`] parses that method's `opts_json` (one
//! understood option, `"scale"`), and [`error::map_render_slide_error`]
//! closes the last gap `render::RenderSlideError`'s own doc comment
//! flagged ("not yet mapped to the frozen SPEC-07 error catalog").
//!
//! **Fourth slice (this run)**: [`engine::Engine::verify`] — App. L C.2's
//! frozen `verify(opts_json) -> report_json` — makes [`verify`]'s already-
//! real, already-tested detector run reachable from the `Engine` facade
//! for the first time (it had no caller outside its own tests). It is a
//! wiring change, not a widening: exactly one of SPEC-06's nine diagnostic
//! classes is implemented, all three oracles still report `not_run`, and
//! `Engine::verify`'s own doc comment spells out what a clean report from
//! it does and does not entitle a consumer to conclude.
//!
//! **Fifth slice (this run)**: [`open_options`] finally makes
//! `Engine::open`'s `opts_json` parameter *do* something. Until now it was
//! bound to `_opts_json` and discarded, so a caller tightening an engine
//! ceiling (App. L C.1 / API-REQ-19) got neither an error nor an effect.
//! It now parses into the real `OpcLimits`/`XmlLimits` the open path
//! already threads into `xenon_model::package::Package::open`, and those
//! limits are retained on the [`engine::Engine`] for the operations that
//! run after `open`. Every failure is a typed `E_INVALID_ARG`; nothing
//! silently falls back to defaults. [`json`] is where the hand-rolled JSON
//! scanner [`model_view`] wrote first now lives, so both callers share one
//! parser instead of two.
//!
//! **Sixth slice (this run)**: [`timeline`] gives `Engine::compile_timeline`
//! (API-REQ-18 / App L C.2) its serializer, and with it gives
//! `xenon-anim` — real, tested, and until now called from nothing but its
//! own test suite — its first production call site. It is a projection of
//! what that compiler already models, not new compilation: read
//! [`timeline`]'s own doc comment for the field-by-field account of which
//! Appendix E §3 schema fields are filled (seven) and which are absent
//! because no layer below computes them.
//!
//! **Seventh slice (this run)**: [`engine::Engine::thumbnail_png`] — the
//! first `Engine` method that actually rasterizes at a *different* scale
//! than the source, not merely a second caller of the same render path.
//! It is a real composition of what already existed rather than new
//! rendering capability: [`render::render_slide_png_with_theme`]'s
//! existing App K B.10/B.52 render-scale parameter, driven from SPEC-05
//! RN-REQ-8's "longest edge equals `max_edge_px`, no upscaling, never
//! post-downsampled" rule, sharing [`error::map_render_slide_error`] with
//! `render_png` (that function gained its one `RasterError::PixelCap` ->
//! `E_RESOURCE` classification this run, motivated by `thumbnail_png`
//! being the first caller likely to hit a render-pixel ceiling in
//! practice).
//!
//! **Eighth slice (this run)**: [`schema`] answers SPEC-11's `xenon
//! schema` / CLI-REQ-10 ("no CLI-private JSON shapes; `xenon schema` can
//! print each") with the *evidence-based* answer rather than the assumed
//! one. Appendix E and Appendix L both say the thirteen `.schema.json`
//! artifacts are repository files; a repository-wide search finds none, so
//! for seven of the eight kinds SPEC-11/CLI-REQ-10 name, that module
//! records why this build cannot publish them, one checked reason per
//! kind. The eighth, `error-0.1`, it *generates* — from
//! [`error::XnCode::ALL`] and the record builder's own version constant,
//! cross-checked in test against the top-level keys a real
//! [`error::XnError::record`] emits, in order. See the module's own doc
//! comment for the three places it deliberately diverges from Appendix L
//! C.8's abridged skeleton, and for how weak the word "published" is here.
#![forbid(unsafe_code)]

pub mod bundle;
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
pub(crate) mod json;
pub(crate) mod model_view;
pub mod obs;
pub mod open;
pub(crate) mod open_options;
pub mod pdf;
pub mod presentation;
pub mod render;
pub(crate) mod render_opts;
/// SPEC-11 `xenon schema` / CLI-REQ-10's publication table. Read the
/// module doc comment first: this workspace ships **no** `.schema.json`
/// file, so all but one kind are honestly reported as unpublished with a
/// checked reason, and the one that is published (`error-0.1`) is
/// generated from the record builder rather than transcribed from prose.
pub mod schema;
pub mod shape_kind;
pub mod table;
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
