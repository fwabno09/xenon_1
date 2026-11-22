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
//! **Eighth slice (this run)**: [`transaction`] +
//! [`engine::Engine::apply_transaction`] — SPEC-01 DM-REQ-17's "mutation
//! crosses every boundary as one `apply_transaction(txn_json)` call". This
//! is a *grammar* on top of mutation methods that already existed
//! (`set_run_text`, `set_shape_transform`, `reset_mutations`), not new
//! mutation capability: it is what lets `xenon-ffi`'s `xn_apply_transaction`
//! and `xenon-wasm` reach them at all, since ARCH-REQ-1 forbids those
//! crates from calling `xenon_model::edit` themselves. The
//! transaction-level atomicity DM-REQ-18 requires is real and tested
//! (snapshot/rollback around the whole op list); what is *not* here is
//! App. E's `{txn_id, seq, op, target, old, new}` ChangeSet projection —
//! `last_changeset` still returns the typed log, for the reasons
//! [`engine`]'s own module doc comment already records.
//!
//! **Ninth slice (this run)**: [`schema`] — SPEC-11's `xenon schema`/
//! CLI-REQ-10 self-describing-JSON-Schema surface, closing `docs/Gaps.md`
//! §3's "`schema`: **Absent** — No published JSON Schema documents to
//! print" finding honestly rather than by fabricating documents nothing
//! validates against. A repository-wide search (recorded in full in
//! [`schema`]'s own doc comment) confirms `appendix/appL-body.tex`'s own
//! P0 register: the thirteen `.schema.json` artifacts SPEC-11/CLI-REQ-10
//! presuppose are P0-15, explicitly still open, and none exists anywhere
//! in this repository. So six of the seven kinds `xenon schema --kind K`
//! accepts report themselves **unpublished**, each with a checked,
//! kind-specific reason rather than a generic refusal; the seventh,
//! `error`, is *derived* (not transcribed) from [`error::XnCode::ALL`]
//! and [`error::ERROR_SCHEMA_VERSION`] — the same two constants
//! [`error::XnError::with_details`] itself builds a record from — so it
//! cannot drift from the real record shape it describes.
#![forbid(unsafe_code)]

pub mod bundle;
/// SPEC-07 API-REQ-24's cancellation epoch primitive (`CancelHandle`/
/// `CancelToken`). See the module's own doc comment for why it is a
/// counter rather than a flag, and for exactly which entry points poll it
/// today (only [`render::render_all_slides_cancellable`] — no
/// single-slide [`engine::Engine`] method does yet).
pub mod cancel;
/// SPEC-03 IO-A4's container-level zero-silent-loss detector, wired into
/// its first real (non-test) call site: see the module's own doc comment
/// for the full account of what round 2 left standalone and what this
/// wiring adds.
pub mod container_loss;
/// SmartArt via the PowerPoint-embedded pre-rendered `dsp:` drawing
/// part — the third `p:graphicFrame` sub-kind carved out of the blanket
/// unpaintable filter (after OLE placeholders and tables); see the
/// module's own doc comment for the dsp-only disclosed scope.
pub mod diagram;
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
/// SPEC-11 CLI-REQ-10's `xenon schema` composition: which of the spec's
/// named JSON Schema kinds this build actually publishes (one, `error`,
/// derived from real code) versus which it honestly does not (the rest —
/// see the module's own doc comment for the repository-wide search that
/// checked, rather than assumed, each one).
pub mod schema;
pub mod shape_kind;
pub mod table;
/// `ppt/tableStyles.xml` table-style-derived cell **fill** resolution —
/// the follow-up [`table`]'s own module doc comment always flagged as
/// "explicitly not read here." See this module's own doc comment for the
/// `a:tblStyle` part-layering precedence and the disclosed solid-fill-only
/// scope.
pub mod table_style;
pub mod text;
pub mod text_layout;
pub mod theme;
mod theme_apply;
pub mod themes;
/// SPEC-07 API-REQ-18's Timeline IR serializer — the only production
/// consumer `xenon-anim` has. See the module's own doc comment for
/// exactly which Appendix E §3 fields it fills and which it cannot.
pub(crate) mod timeline;
/// SPEC-19 OBS-REQ-6's render trace: the timed stage timeline a debug
/// bundle carries as `stage_trace.json`. See the module's own doc comment
/// for which pipeline phases are measured, which SPEC-19 stage names are
/// reused verbatim, and exactly how the (nondeterministic) timing values
/// are kept out of everything this workspace byte-compares.
pub mod trace;
/// SPEC-01 DM-REQ-17's frozen transaction grammar — the JSON envelope
/// `engine::Engine::apply_transaction` dispatches. See the module's own doc
/// comment for the three-op scope, the `E_INVALID_ARG` vs.
/// `E_MUTATION_REJECTED` split, and the one target form it recognizes but
/// does not resolve.
pub(crate) mod transaction;
/// SPEC-06's first production `verify()` entry point: see the module's
/// own doc comment for exactly what real-file wiring lands here and what
/// (most of the taxonomy, all three oracles) honestly still does not.
pub mod verify;
/// Legacy VML preview-image lookup for `p:oleObj` graphic frames — the
/// narrow `<v:shape id>` -> `<v:imagedata o:relid>` reader
/// [`image::resolve_slide_ole_preview_images`] drives. See the module's
/// own doc comment for the full `vmlDrawing`-relationship mechanism.
pub(crate) mod vml;
mod xml_edit;
