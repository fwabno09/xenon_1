//! SPEC-06's own "Interfaces" line ("Rust sketch as v1.5 (`verify()`,
//! `diagnostics_schema()`)") -- the first production `xenon-core` entry
//! point that actually calls into `xenon_verify`. `xenon-verify`'s own
//! top-level doc comment (as of its first slice) says plainly: "no CLI
//! `xenon verify` command exists, no production `xenon-core` function
//! calls into `xenon-verify` yet" -- only a dedicated integration test
//! (`tests/verify_off_slide_e2e.rs`) wired the pieces together by hand.
//! [`verify_document`] is that missing production entry point: real
//! `.pptx` bytes in, one real, multi-slide [`Report`] out, driving every
//! `xenon-model`/`xenon-layout`/`xenon-verify` step this crate already
//! ships -- for **every** slide-typed part in the deck's own presentation
//! order, not just a single-slide fixture (round 1's own test only ever
//! exercised one slide).
//!
//! **Later round**: the work is split in two so it can be reached from
//! both directions. [`verify_package`] is the real body, over an
//! already-open [`Package`]; [`verify_document`] is the bytes-in wrapper
//! that opens the package first. That split is what lets
//! [`crate::engine::Engine::verify`] -- App. L C.2's frozen
//! `verify(opts_json) -> report_json` -- run the same detectors against
//! the `Package` the `Engine` already holds, instead of the `Engine`
//! having to retain a whole second copy of the document's bytes and
//! re-open it on every call. No detector, no report field, and no
//! ordering rule changed in that split; the two behaviors are the same
//! code.
//!
//! **What is real here, precisely**: [`Package::open`], [`slide_size_emu`],
//! [`slide_order`]/[`slide_part_names`], [`lift_part`],
//! [`resolve_shape_rects`], and [`detect_off_slide`] are the exact same
//! functions every other production `xenon-core` entry point (`render.rs`,
//! `pdf.rs`) already calls -- this module is composition across slides
//! plus `Report` assembly, not a new algorithm.
//!
//! **Round 3's own addition: `broken-reference` (DX-A5's "rels: dangling
//! targets" row)**. `xenon_model::package::Package::open` already computes
//! `Package::diagnostics()` -- every dangling *internal* rel-graph edge in
//! the whole container, package-wide, one pass, at open time (IO-REQ-3,
//! `xenon-model/src/rels.rs`'s `build_graph`) -- but round 1/2 never read
//! that list; it was captured into `verify_document`'s own local
//! `lift_diags` (per-part lift diagnostics, a different, smaller list) and
//! then silently dropped. [`map_broken_reference`] is the mapping pass
//! `xenon_verify::diagnostic`'s own top-of-file doc comment already named
//! as the deliberately-deferred "second, separate integration slice": it
//! reads `Package::diagnostics()` once, maps every
//! `xenon_model::diag::Diagnostic::BrokenReference` entry into this
//! crate's own `DiagnosticClass::BrokenReference` taxonomy record, and
//! pools those in with the off-slide detector's own findings before
//! `Report::set_diagnostics` sorts everything together -- exactly the
//! "detection site is upstream but the reporting contract lives here"
//! pattern spec06.tex's own DX-A6 paragraph documents for `duplicate-id`,
//! applied here to `broken-reference` instead. See
//! [`map_broken_reference`]'s own doc comment for the severity
//! self-contradiction this mapping had to pick a reading for.
//!
//! **Authored in round 8, landed in round 9 (`loop/spec06-detectors-r8` was
//! implemented and fully tested but never merged; round 9 rebased its three
//! commits onto current master with no logic changes -- see that round's
//! own commit for the merge-base delta and the fresh sabotage-then-revert
//! proof): `collision` (DX-A2) and `reading-order`
//! (DX-A4)**, both real detectors in `xenon-verify`
//! (`xenon_verify::collision` / `xenon_verify::reading_order`; each
//! module's own doc comment quotes its registry rule verbatim and records
//! the spec self-contradictions it had to pick a side in). They are wired
//! through [`run_geometry_detectors`], which runs them over the *same*
//! `resolve_shape_rects` output [`detect_off_slide`] already consumes on
//! the same slide loop pass -- no second geometry resolution, no second
//! traversal of the shape tree beyond the one [`collect_shape_facts`]
//! walk that supplies the per-shape facts a `ResolvedRect` does not
//! carry (text-bearing, content-bearing, `a:pPr@rtl`, and DX-A2's
//! opacity tri-state). Those facts are computed *here* rather than in
//! `xenon-verify` for the ARCH-REQ-1 reason that crate's detectors
//! already document: `xenon-verify` has no `xenon-model` edge, and this
//! crate is the layer that already holds the lifted parts.
//!
//! **This round's own addition: `unsupported-script`.** A real detector
//! (`xenon_verify::unsupported_script::detect_unsupported_script`, not a
//! mapping pass -- that module's own doc comment records exactly why no
//! upstream diagnostic exists for it to map, unlike `broken-reference`)
//! over `xenon-layout`'s own UAX #24 script itemizer
//! (`xenon_layout::itemize::itemize_by_script`, already real and shipped
//! for LR-REQ-4/5, just not previously reachable from any render or
//! verify entry point -- see that detector module's own doc comment for
//! the exact "not wired in" citations this claim rests on, including
//! `xenon_core::text::ResolvedTextRun::family`'s own independent
//! confirmation). Wired through the same [`run_geometry_detectors`] call
//! site as `collision`/`reading-order`, over the same per-shape
//! [`collect_shape_facts`] walk -- which now also collects each
//! text-bearing shape's own full text content ([`shape_text`],
//! [`ShapeFacts::text`]), the one extra fact this detector needs that a
//! `ResolvedRect` does not carry, gathered directly from the already-
//! lifted `xenon_model::tree::Run::text` (no new tree walk, no `xenon-
//! core::text` involvement -- that module resolves shaped *glyphs*, a
//! different and heavier thing than the plain authored text string this
//! detector itemizes).
//!
//! **This round's own addition: `unsupported-feature`, `p:animEffect`
//! sub-case only.** spec06.tex's own registry row reads "construct
//! carried opaque/approximated (SPEC-15 grid, SPEC-05 RN-REQ-1a/1b,
//! SPEC-08 AC-REQ-4/6)" -- three independent sub-cases. This round closes
//! only the AC-REQ-4/6 one: `xenon_anim::node::compile_timing` (the same
//! timing compiler [`crate::engine::Engine::compile_timeline`] already
//! calls, reused here directly rather than re-implemented) is called over
//! each slide's already-lifted `root_unknown`/`tree`, and
//! [`collect_unsupported_anim_effects`] walks the returned tree for every
//! `p:animEffect` whose `filter` classified opaque (outside
//! `effects_set_v0`) AND whose `p:spTgt@spid` resolved to a real shape,
//! reporting one real `DiagnosticClass::UnsupportedFeature` record per
//! such behavior -- the same "detection site is upstream (`xenon-anim`),
//! reporting contract lives here" split [`map_broken_reference`]'s own
//! doc comment already documents for `broken-reference`. The SPEC-15 grid
//! sub-case and the SPEC-05 RN-REQ-1a/1b image-poster sub-case are not
//! touched by this round at all -- no detector for either exists yet.
//!
//! **A later round's own addition: `unsupported-feature`'s SPEC-05
//! RN-REQ-1a/1b image-poster sub-case (SPEC-17 MEDIA-REQ-3's own "poster
//! honesty").** The gap the paragraph just above named -- an EMF/WMF-
//! backed `p:pic` (or shape-own `a:blipFill`) whose bytes fall back to
//! [`xenon_raster::placeholder::metafile_placeholder`]'s deterministic
//! hatch left zero diagnostic trail -- is closed by
//! [`collect_media_poster_diagnostics`]: it reuses
//! [`crate::image::resolve_slide_images`] (the identical per-shape raw-
//! bytes resolution `crate::render`'s own production entry points already
//! call) and [`xenon_raster::render::classify_image_bytes`] (a small,
//! drift-guarded public wrapper around the *exact* PNG/JPEG/GIF/metafile
//! dispatch `xenon_raster::render::paint_scene`'s own per-shape decode
//! already runs -- see that function's own doc comment) to ask, per
//! `p:pic`, whether this exact slide's real render would paint a media
//! placeholder (the metafile hatch, or -- since the raster dispatch's
//! RN-REQ-1b final arm landed -- the generic unrecognized-raster tile),
//! without running the raster backend at all. The SPEC-15 grid sub-case
//! remains untouched -- no detector for it exists yet.
//!
//! **This round's own addition: `contrast`/min-size (DX-A3).**
//! `xenon_verify::contrast::detect_contrast` was already complete and
//! fully tested (its own module doc comment records the WCAG math and the
//! three spec self-contradictions it had to pick a reading for) but,
//! before this round, called from nowhere in production -- the same
//! "built but unwired" gap this module's own earlier rounds already
//! closed for `collision`/`reading-order`/`unsupported-script`. Wired
//! through [`collect_contrast_runs`], a *new*, separate per-slide call
//! site (not folded into [`run_geometry_detectors`]: contrast is run-keyed,
//! not rect-keyed, and needs a fact no other detector here does -- the
//! slide's own resolved theme/color-scheme chain) that assembles one
//! [`xenon_verify::contrast::ContrastRun`] per non-empty text run from data
//! this crate already has real resolvers for: [`crate::text::
//! resolve_slide_text_runs`] for each run's own resolved color/size (the
//! same resolver [`crate::render::resolve_slide_scene_with_theme`] already
//! calls for painting), [`crate::text::resolve_slide_run_styles`] for the
//! matching run's own direct `a:rPr@b` (bold selects DX-REQ-9's relaxed
//! large-text threshold), the already-resolved `rects` this slide's own
//! [`resolve_shape_rects`] call produced (a rect-less run -- no `a:xfrm`,
//! same boundary [`run_geometry_detectors`]'s own doc comment already
//! states -- is skipped, never fabricated), and [`shape_background_fill`]
//! for the run's own owning shape's direct fill, resolved against the
//! slide's real theme (via [`resolve_shape_fill_full`]/
//! [`resolve_shape_gradient_fill`]) rather than merely classified the
//! opacity-only way [`shape_opacity`] does for collision. DX-REQ-15's own
//! walk order is `background = [shape fill, then this slide's own total
//! [`resolve_slide_background`] result]` -- **the group-fill tier is
//! deliberately not resolved** (an authored `a:grpFill` shape's own
//! background layer degrades to [`BackgroundFill::None`], falling straight
//! through to the slide background, the same "not yet, honestly absent"
//! narrowing [`crate::theme::collect_fills`]'s own doc comment already
//! takes for the identical tier), a real, named scope gap, not a silent
//! one. `theme`/`clr_map`/`scheme` are resolved once per slide via a local
//! [`find_rel_target`] (a small, deliberate duplicate of
//! `crate::render`'s own private helper of the same name and behavior --
//! `render.rs` cannot be edited to make it `pub(crate)` this round, the
//! same "duplicated rather than reused across a module boundary that
//! cannot be crossed" posture `xenon_verify::contrast`'s own
//! `LINEARIZE_LUT` doc comment already documents for an analogous
//! cross-crate case) rather than the full layout/master placeholder-chain
//! machinery [`crate::render::resolve_slide_scene_with_theme`] uses for
//! painting -- a deliberately narrower, "direct properties resolved
//! against the real theme, no placeholder-chain inheritance" slice,
//! matching the scope every other detector wired through this module
//! already keeps.
//!
//! **This round's own addition: `duplicate-id` (sem-11 of spec06.tex's
//! "Semantic-oracle check enumeration (the 42)"), the widened
//! [`xenon_verify::diagnostic::DiagnosticClass`]'s first wired class.**
//! [`map_duplicate_id`] maps every `xenon_model::diag::Diagnostic::
//! DuplicateId` the per-slide lift pass already pushes into
//! `lift_diags` (real since DM-A1 was first implemented -- `xenon_model
//! ::lift::Ctx::alloc_id`, unread past lift time before this round) into
//! a real `DiagnosticClass::DuplicateId` record, reconstructing the
//! Appendix E detail dictionary's `ordinal`/`suffix` fields from a local
//! per-part counter (see that function's own doc comment for why the
//! reconstruction is provably exact, not a guess). This does **not**
//! flip `oracles.semantic.status` to `ran`: that status has no partial
//! form, and 1 real check out of the named battery's 42 is not "the
//! oracle ran" by any reading of DX-REQ-19 -- the `reason` string states
//! the honest fraction instead (see the `Oracles` construction below),
//! matching the "no fabricated `ran` result" discipline every earlier
//! round already kept even while landing real geometry/taxonomy
//! detectors of its own. `autofit-mismatch` -- one of
//! the other three classes this round's own enum widening added -- gets no
//! detector here: see its variant's own doc comment in
//! `xenon_verify::diagnostic` for its exact unwired state.
//!
//! **A later round's own addition: `invalid-value`** (the dominant
//! failure class of spec06.tex's "Semantic-oracle check enumeration (the
//! 42)" value-validation rows), the fourth widened `DiagnosticClass`
//! variant to go live -- an upstream-mapping pass like `duplicate-id`,
//! not a fresh detector like `placeholder-orphan`: both
//! `xenon_model::diag::Diagnostic::InvalidValue` (package-open rows +
//! per-part lift anomalies) and `xenon_anim::diag::Diagnostic::
//! InvalidValue` (AC-REQ-11 clock-value clamps) now carry Appendix E's
//! own structured `{attr, raw, handling, clamped_to}` dictionary at their
//! emission sites, and [`map_invalid_value`] surfaces all three streams
//! (package-open, per-slide lift, per-slide timing compile) as real
//! `DiagnosticClass::InvalidValue` records -- see that function's own doc
//! comment for the attribution rules, and note what this deliberately is
//! **not**: the enumerated sem-14..30/37..42 value *checks* themselves
//! (rot-in-range, run-size bounds, color-hex parses, ...) are still
//! unimplemented upstream -- this pass reports what the open/lift/compile
//! paths already diagnose, it does not add new validation.
//!
//! **A later round's own addition: `placeholder-orphan` (sem-08..10 of
//! spec06.tex's "Semantic-oracle check enumeration (the 42)")**, the
//! third of the widened `DiagnosticClass` variants to get a real detector.
//! Unlike `duplicate-id`, this is **not** an upstream-mapping pass -- no
//! `xenon_model::diag::Diagnostic` variant carries this fact, because
//! LR-REQ-23 placeholder-chain matching itself has never run before
//! verify time. [`detect_placeholder_orphans`] is the real detection: it
//! walks a slide's own top-level placeholder shapes and asks
//! `xenon-layout`'s own [`resolve_placeholder_property`] (LR-A1 step 3's
//! generic matching/level-walk, already real and shipped for the geometry
//! category) whether each one matches a placeholder on the slide's own
//! *layout* (`master_tree: None` -- see that function's own doc comment
//! for exactly why only the layout level is asked, not the full chain).
//! The layout part itself is resolved and lifted the same two-step way
//! `contrast`'s own block does ([`find_rel_target`] +
//! [`try_lift_named_part`], the latter a fresh duplicate of `render.rs`'s
//! own private helper of the same name, the same "cannot cross this
//! module boundary this round" reasoning [`find_rel_target`]'s own doc
//! comment already gives for its own duplication). See
//! [`xenon_verify::diagnostic::DiagnosticClass::PlaceholderOrphan`]'s own
//! doc comment for the severity self-contradiction this addition had to
//! resolve (picked `info`, with the reasoning recorded there).
//!
//! **What is still honestly missing** (this run's own scope line, not a
//! silent gap): 3 of the 9 v0.1 detector classes (`off-slide`,
//! `broken-reference`, `collision`, `reading-order`, `unsupported-script`,
//! `unsupported-feature` (animEffect-filter sub-case only), and now
//! `contrast`/min-size are the seven landed so far; `overflow` in
//! particular is *blocked*, not merely
//! unstarted -- its registry rule thresholds a "recorded overflow extent
//! ... after autofit" that no part of this workspace computes, since
//! `xenon-layout`'s own crate doc comment lists autofit and vertical line
//! stacking among its unimplemented pieces); DX-A2's picture-*header*
//! opacity sniffing, so every `p:pic` and every fill this pass cannot
//! resolve classifies as the registry's own `unknown` and lands at `info`
//! severity; the placeholder-role tier of DX-REQ-10's reading-order
//! derivation; for `broken-reference`, DX-A5's sub-check accounting after
//! this round's own widening: *dangling internal rel edges* (package-wide)
//! and timing/`spid` targets ([`map_anim_broken_target`], the
//! `anim_target_missing` detail mode) are mapped; notes-slide links turned
//! out to need no new detector at all -- a slide's `notesSlide`
//! relationship is a plain internal rel edge, so a dangling one was
//! already caught by the package-wide [`map_broken_reference`] pass (kind
//! classifies `"other"`, Appendix E's closed enum having no notes value,
//! and the finding attributes to the owning slide's own real number via
//! `slide_of_part`; `verify_broken_reference_timing_e2e.rs` proves both
//! directions with a real dangling and a real resolvable notes edge);
//! still NOT surfaced here are the `external_never_fetched` detail mode
//! (external-mode media edges are not walked at all) and the
//! missing-relationship-*row* media sub-case, which stays exclusively in
//! the Timeline IR's own diagnostics (see [`map_anim_broken_target`]'s own
//! doc comment for that gap and for why the dangling-media-edge case is
//! deliberately *not* double-mapped from the IR side);
//! the `unsupported-feature` SPEC-15 grid sub-case (the SPEC-05
//! RN-REQ-1a/1b image-poster sub-case named above is now closed, see
//! [`collect_media_poster_diagnostics`]); every oracle still reports
//! `status: not_run`
//! (`geometry`/`perceptual` both still plain `not_implemented`/
//! `raster:false`; `semantic` names its real wired fraction in its
//! own `reason` string -- see the `Oracles` construction below for the
//! current honest count and what it deliberately excludes -- but
//! stays `not_run`, never a fabricated `ran`);
//! `fontset_fp` is now the real FONT-REQ-1/LR-REQ-26 SHA-256 fingerprint
//! of this engine's own canonical `engine-only` FontSet
//! ([`crate::fonts::engine_only_fontset_fingerprint`]), not the
//! long-hardcoded `"unset"` placeholder this doc comment used to claim
//! was permanent ("no fontset-fingerprint computation exists anywhere in
//! this workspace" -- true when first written, false since
//! `xenon_core::fonts::FontSet::fingerprint` landed, and only corrected
//! here); `tolerances_version` remains a genuinely separate, still-open
//! SPEC-10 gap this change does not touch. The input
//! document's real SHA-256 is now wired through via
//! [`xenon_model::package::Package::input_sha256`] (IO-REQ-23's
//! fingerprint, computed at open time); and A16
//! truncation. A per-slide XML-parse or lift failure degrades that one
//! slide to a `skipped_detectors` entry rather than failing the whole
//! document (see [`verify_document`]'s own doc comment) -- no real
//! 00_smoke fixture actually exercises that path (every slide in every
//! corpus fixture parses and lifts cleanly), so it is defensive, honestly
//! unproven-by-a-real-file code, not a claim this run tested it.

use std::collections::BTreeMap;

use xenon_anim::diag::Diagnostic as AnimDiagnostic;
use xenon_anim::node::{compile_timing, EffectClassification, TimingNode};
use xenon_layout::color::ResolvedColor;
use xenon_layout::geometry::{resolve_shape_rects, ResolvedRect};
use xenon_layout::placeholder::resolve_placeholder_property;
use xenon_model::diag::{Diagnostic as ModelDiagnostic, InvalidValueHandling};
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_model::tree::{Shape, ShapeNode, ShapeTree};
use xenon_opc::container::OpcLimits;
use xenon_raster::backend::ImageCrop;
use xenon_raster::placeholder::MetafileKind;
use xenon_raster::render::{classify_image_bytes, ImageBytesClass};
use xenon_verify::collision::{detect_collision, CollisionShape, Opacity};
use xenon_verify::contrast::{detect_contrast, BackgroundFill, ContrastRun};
use xenon_verify::diagnostic::{
    Diagnostic, DiagnosticClass, GeometryEmu, Hint, HintAction, ObjectId, Severity,
};
use xenon_verify::json::JsonValue;
use xenon_verify::off_slide::detect_off_slide;
use xenon_verify::reading_order::{detect_reading_order, ReadingOrderShape};
use xenon_verify::report::{DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report};
use xenon_verify::unsupported_script::{detect_unsupported_script, TextShape};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

use crate::cancel::CancelToken;
use crate::error::{map_package_error, XnError};
use crate::fonts::{engine_only_fontset_fingerprint, family_canonical_name, typeface_substitution};
use crate::image::resolve_slide_images;
use crate::json::{array_elements, object_fields, parse_string, skip_ws};
use crate::presentation::{slide_order, slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};
use crate::render::slide_part_names;
use crate::shape_kind::{
    slide_malformed_table_frame_ids, slide_unrecognized_graphic_frames, CHART_GRAPHIC_DATA_URI,
};
use crate::text::{resolve_slide_run_styles, resolve_slide_text_runs};
use crate::theme::{
    effective_clr_map, element_local_name, read_clr_map, read_color_scheme, read_font_scheme,
    resolve_shape_fill_full, resolve_shape_gradient_fill, resolve_slide_background, ClrMap,
    ColorScheme, FontScheme,
};

/// Best-effort `kind` classification for a broken-reference detail record
/// (Appendix E's own broken-reference detail dictionary: closed enum
/// `"image"|"media"|"hyperlink"|"timing"|"layout"|"other"`) from the
/// dangling edge's own relationship-type URI -- the only place this
/// information is still available (`xenon_model::diag::Diagnostic::
/// BrokenReference` itself carries only `source`/`id`/`target`, not the
/// edge's `type_uri`). Suffix match on the URI's own trailing
/// relationship-type segment, the same "Transitional/Strict URI bases
/// share this leaf segment" recipe `crate::presentation::find_rel_edge`'s
/// own doc comment already documents for `/slideLayout`/`/slideMaster`.
/// `"timing"` has no distinct rel-type URI of its own (animation targets
/// resolve by `spid` inside the slide XML, not through a rels edge at
/// all) so it can never come out of *this* classifier -- honestly absent
/// rather than guessed. The timing sub-case is reported by
/// [`map_anim_broken_target`] instead, whose detail follows Appendix E's
/// own worked example (`context:"timing"`, no `kind` field at all -- see
/// that function's doc comment) rather than this URI-suffix recipe. Note
/// also that a dangling `/notesSlide` edge lands in the `"other"` arm
/// below: Appendix E's closed `kind` enum has no notes-specific value, so
/// `"other"` is the only honest classification for it.
fn broken_reference_kind(type_uri: &str) -> &'static str {
    if type_uri.ends_with("/image") {
        "image"
    } else if type_uri.ends_with("/hyperlink") {
        "hyperlink"
    } else if type_uri.ends_with("/slideLayout") || type_uri.ends_with("/slideMaster") {
        "layout"
    } else if type_uri.ends_with("/video")
        || type_uri.ends_with("/audio")
        || type_uri.ends_with("/media")
    {
        "media"
    } else {
        "other"
    }
}

/// Map one upstream, already-computed
/// [`xenon_model::diag::Diagnostic::BrokenReference`] into this crate's
/// own SPEC-06 `DiagnosticClass::BrokenReference` taxonomy record. See
/// this module's own top-of-file doc comment for why the detection site
/// (package-open-time rel-graph validation) and the reporting contract
/// (this function) are deliberately different layers.
///
/// **Severity, a spec self-contradiction this function had to pick a
/// reading for**: spec06.tex's own "Diagnostic class registry (normative;
/// full)" table states `broken-reference` is `error` severity. Appendix E
/// disagrees with that table two independent ways: its "Complete
/// per-class diagnostic examples (v1.9)" section labels its own
/// `broken-reference` worked example `(warning)`, and its "Severity
/// policy rationale (per class)" section gives the explicit reason --
/// "broken-reference = warning (renders degrade but render)". This
/// function follows the v1.9/rationale reading over the older
/// class-registry table, the same "newer, more detailed,
/// internally-consistent material wins over an older condensed one"
/// precedent `xenon_verify::diagnostic`'s own module doc comment already
/// applies to a different spec06 field-naming contradiction.
///
/// `object_id` uses [`ObjectId::derive_part`] (a part-level identity --
/// this diagnostic is about a relationship edge, not a shape) rather than
/// a shape id, since `source` is a *part* name (`ppt/presentation.xml`,
/// a slide, a layout, ...), never a `cNvPr`-bearing shape. `slide` is the
/// real presentation-order slide number when `source` is itself a real
/// slide part (looked up in `slide_of_part`, the same map
/// [`verify_document`] already builds from its own real [`slide_order`]
/// result), and the documented `0` ("document-level", Appendix E's own
/// JSON-schema comment) otherwise -- e.g. a broken image rel on a
/// slideLayout/slideMaster part, or a broken `p:sldId` edge on
/// `ppt/presentation.xml` itself, are not attributable to any one slide.
fn map_broken_reference(
    package: &Package,
    source: &str,
    rel_id: &str,
    target: &str,
    slide_of_part: &BTreeMap<&str, u32>,
) -> Diagnostic {
    let kind = package
        .rel_graph()
        .edge(source, rel_id)
        .map_or("other", |edge| broken_reference_kind(&edge.type_uri));
    let object_id = ObjectId::derive_part(source);
    let slide = slide_of_part.get(source).copied().unwrap_or(0);
    let message = format!(
        "relationship {rel_id} on {source} targets {target:?}, which does not resolve to a part in this package"
    );
    let detail = vec![
        ("kind".to_string(), JsonValue::str(kind)),
        ("mode".to_string(), JsonValue::str("dangling_id")),
        ("rel_id".to_string(), JsonValue::str(rel_id)),
        ("target".to_string(), JsonValue::str(target)),
    ];
    let hint = Hint {
        action: HintAction::FixReference,
        params: vec![("rel_id".to_string(), JsonValue::str(rel_id))],
    };
    Diagnostic::new(
        DiagnosticClass::BrokenReference,
        Severity::Warning,
        slide,
        object_id,
        None,
        message,
    )
    .with_detail(detail)
    .with_hint(hint)
}

/// Map one upstream, already-computed
/// [`xenon_anim::diag::Diagnostic::BrokenTarget`] (AC-REQ-2: a
/// `p:spTgt@spid` that resolves to no shape in this slide's own tree --
/// `xenon_anim::target::resolve_spid` is where the broken-ness was
/// decided; this function only re-reports it) into this crate's own
/// SPEC-06 `DiagnosticClass::BrokenReference` taxonomy record -- DX-A5's
/// "timing targets (spid resolution)" sub-case, sem-31 of spec06.tex's
/// "Semantic-oracle check enumeration (the 42)" ("timing spid targets
/// resolve" -> "broken-reference (timing)"). The same "detection site is
/// upstream, reporting contract lives here" split [`map_broken_reference`]
/// documents for the rel-graph sub-case, applied to the second of DX-A5's
/// named sub-cases; DX-A5's own "the walker is the *only* place
/// broken-ness is decided (detectors elsewhere consume its output)" rule
/// is kept in exactly that sense -- `resolve_spid` decided, this pass
/// consumes the pushed diagnostic verbatim, and nothing here re-derives
/// resolution.
///
/// **This is deliberately dual-surface, and Appendix E says so in as many
/// words**: the same underlying fact already reaches a
/// `Engine::compile_timeline` caller inside the Timeline IR document's own
/// `diagnostics[]` array (`xenon_core::timeline::push_diagnostic`).
/// Appendix E's v1.9 worked example for this exact record is captioned
/// "timing-broken-target (warning) -- **emitted inside IR envelope AND
/// report**" -- one fact, two surfaces, sanctioned by name. Within *this*
/// report it still appears exactly once.
///
/// **The detail dict, and the spec self-contradiction it had to pick a
/// reading for.** Appendix E's "Detail-field dictionaries" entry for
/// broken-reference lists a closed field set (`rel_id`; `kind`;
/// `expected_part` or `target` "exactly one, by mode"; `mode`; "timing
/// context adds `spid`") that is not satisfiable honestly for this mode:
/// a timing target is a shape id resolved inside the slide XML, so there
/// is no `rel_id` to name and no part-shaped `expected_part`/`target` for
/// the "exactly one" rule to pick (fabricating either would be worse than
/// omitting it). The same appendix's own v1.9 worked example resolves
/// this: its detail is exactly
/// `{"context":"timing","spid":"99","mode":"anim_target_missing"}` --
/// no `rel_id`, no `kind`, no part field, `spid` as a *string*, and a
/// `context` key the dictionary's closed set never lists. This function
/// follows that worked example verbatim, the identical "newer, more
/// detailed v1.9 material wins" reading [`map_broken_reference`]'s own
/// severity paragraph already established for this class (and severity
/// here is `warning` for that same reason). No `hint`: the worked example
/// carries none, and `fix_reference`'s own params dictionary wants the
/// `rel_id` this record honestly does not have.
///
/// `object_id` is [`ObjectId::derive_part`] of the slide part: the target
/// shape *does not exist*, so there is no real shape [`ObjectId`] to
/// address and DX-INV-2 forbids fabricating the `derive_shape` value the
/// missing shape would have had (nothing an `xenon inspect` consumer
/// could ever address) -- the same part-level-identity posture
/// [`map_broken_reference`] already takes for records that are not about
/// a live shape. `geometry` is `None` for the same reason.
///
/// **Why the sibling `xenon_anim::diag::Diagnostic::BrokenMediaReference`
/// is deliberately NOT mapped here** (the other timing-adjacent upstream
/// broken-reference shape, pushed by `xenon_anim::media::
/// collect_media_deps`, which `Engine::compile_timeline` runs but this
/// verify pass does not). Its two sub-cases, decided separately:
///
/// * **Dangling media relationship** (the `Relationship` row exists, its
///   `Target` part is absent -- `anim-media.pptx`'s own authored case):
///   that exact fact is *already* in this report, from the package-wide
///   [`map_broken_reference`] pass over `Package::diagnostics()` (kind
///   `"media"`, mode `"dangling_id"`, the real `rel_id`, the real
///   authored target -- `build_graph` flags every dangling internal edge
///   package-wide, whatever part references it). Mapping the IR-side
///   record too would put the identical fact in this one report twice
///   under the same class -- precisely the double-count DX-A5's "one
///   definition of broken" rule exists to prevent. The IR envelope
///   keeping its own copy is the same sanctioned dual-surface split as
///   the `BrokenTarget` paragraph above -- two *surfaces*, never two
///   records in one surface.
/// * **Missing relationship row** (an `a:videoFile`/`a:audioFile`
///   `r:link`/`r:embed` id with no `Relationship` row at all): not
///   covered by the rel-graph pass (there is no edge to classify) and
///   *not mapped here either* -- Appendix E's closed `mode` enum has no
///   honest value for it (`missing_part` asserts a row naming a part;
///   `dangling_id` is already this report's name for the row-exists case,
///   and giving one mode two meanings would break the field consumers
///   branch on, per the appendix's own class quick-reference card). That
///   sub-case therefore stays exclusively in the Timeline IR's own
///   diagnostics -- a real, named scope gap of this report surface, not a
///   silent one, until a schema-minor detail addition names a mode for
///   it.
fn map_anim_broken_target(part_name: &str, spid: u32, slide_number: u32) -> Diagnostic {
    let message = format!("animation targets shape id {spid} which does not exist");
    let detail = vec![
        ("context".to_string(), JsonValue::str("timing")),
        ("mode".to_string(), JsonValue::str("anim_target_missing")),
        ("spid".to_string(), JsonValue::str(spid.to_string())),
    ];
    Diagnostic::new(
        DiagnosticClass::BrokenReference,
        Severity::Warning,
        slide_number,
        ObjectId::derive_part(part_name),
        None,
        message,
    )
    .with_detail(detail)
}

/// Map one upstream, already-computed
/// [`xenon_model::diag::Diagnostic::DuplicateId`] into this crate's own
/// SPEC-06 `DiagnosticClass::DuplicateId` taxonomy record (Appendix E's
/// own detail dictionary -- `cnvpr_id`/`ordinal`/`suffix`, all required,
/// `appendix/appE.tex:364-365`). This is the "second, separate
/// integration slice" `xenon_verify::diagnostic`'s own top-of-file doc
/// comment already named for `duplicate-id` specifically: the detection
/// site ([`xenon_model::lift::Ctx::alloc_id`], at per-part lift time) and
/// the reporting contract (this function) are deliberately different
/// layers -- the same "detection site is upstream, reporting contract
/// lives here" split [`map_broken_reference`]'s own doc comment already
/// documents for `broken-reference`, applied here to the exact case
/// spec06.tex's own DX-A6 paragraph names for `duplicate-id`, and to
/// sem-11 of the "Semantic-oracle check enumeration (the 42)" battery
/// ("cNvPr ids unique per part (else :dup path taken)").
///
/// `ordinal`/`suffix` are not carried by the upstream
/// [`ModelDiagnostic::DuplicateId`] record itself (only `part` and
/// `cnvpr_id` are) -- the caller ([`verify_package_cancellable`]'s own
/// per-slide loop) reconstructs `ordinal` by counting, in the document
/// order `lift_diags` itself preserves, how many `DuplicateId` records
/// this same part has already carried for this exact `cnvpr_id`. That
/// running count is guaranteed to equal [`Ctx::alloc_id`]'s own `*count`
/// value at push time: both start at zero for a fresh `cnvpr_id` and
/// increment once per occurrence, in the identical document order the
/// lift pass itself walks (`Ctx::dup` is a fresh `BTreeMap` per
/// [`lift_part`] call, matching the fresh counter the caller keeps per
/// part, per slide). `object_id` uses the identical
/// [`ObjectId::derive_shape_dup`] formula the lift pass itself already
/// used to key the duplicate shape -- the same id an `xenon inspect`
/// consumer already addresses that exact shape by, so this diagnostic is
/// addressable by a real, already-live [`ObjectId`], never a fabricated
/// one (DX-INV-2).
///
/// Severity is fixed `warning` (Appendix E's "Severity policy rationale":
/// "identity ambiguity threatens agent addressing"); no `hint` (the
/// Appendix E "Class quick-reference" card lists `duplicate-id`'s own
/// hint action as `none`).
fn map_duplicate_id(part: &str, cnvpr_id: u32, ordinal: u32, slide_number: u32) -> Diagnostic {
    let suffix = format!(":dup{ordinal}");
    let object_id = ObjectId::derive_shape_dup(part, cnvpr_id, ordinal);
    let message = format!(
        "duplicate cNvPr id {cnvpr_id} in {part}; deterministic {suffix} identity assigned"
    );
    let detail = vec![
        ("cnvpr_id".to_string(), JsonValue::Int(i64::from(cnvpr_id))),
        ("ordinal".to_string(), JsonValue::Int(i64::from(ordinal))),
        ("suffix".to_string(), JsonValue::str(suffix)),
    ];
    Diagnostic::new(
        DiagnosticClass::DuplicateId,
        Severity::Warning,
        slide_number,
        object_id,
        None,
        message,
    )
    .with_detail(detail)
}

/// Appendix E's own 256-byte cap on the `invalid-value` detail
/// dictionary's `raw` field ("capped 256 bytes, escaped" -- escaping is
/// [`JsonValue`]'s serializer's job, the cap is this function's).
/// Truncation backs off to the nearest char boundary so the capped string
/// stays valid UTF-8 (a mid-scalar cut would be a panic in the slice and
/// mojibake on the wire); the cap therefore lands at *at most* 256 bytes,
/// occasionally 1..3 short, which is the only reading that satisfies both
/// "capped 256 bytes" and "escaped [i.e. still well-formed text]" at once.
fn cap_raw_256(raw: &str) -> &str {
    if raw.len() <= 256 {
        return raw;
    }
    let mut end = 256;
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    &raw[..end]
}

/// Map one upstream, already-computed `invalid-value` diagnostic --
/// [`ModelDiagnostic::InvalidValue`] (package-open + per-part lift time)
/// or [`AnimDiagnostic::InvalidValue`] (per-slide timing-compile time),
/// both carrying the identical structured field set -- into this crate's
/// own SPEC-06 [`DiagnosticClass::InvalidValue`] taxonomy record
/// (Appendix E's own detail dictionary, `appendix/appE.tex:362-363`:
/// `attr`/`raw`/`handling` required, `clamped_to` required exactly when
/// `handling == "clamped"` -- the `Option` encodes that presence rule
/// directly, and the upstream emission sites' own field invariant is
/// "`Some` iff clamped", so this function adds the key exactly when the
/// dictionary requires it and never otherwise). This is the same
/// "detection site is upstream, reporting contract lives here" split
/// [`map_broken_reference`]/[`map_duplicate_id`] already document, closing
/// the "second, separate integration slice" `xenon_verify::diagnostic`'s
/// own top-of-file doc comment left open for this class.
///
/// `object_id` uses [`ObjectId::derive_part`] (a part-level identity):
/// every upstream `invalid-value` is an *attribute/element* anomaly of a
/// part's content, not a fact about one addressable shape -- several
/// sites fire before any shape id exists at all (a rels row, a
/// content-types row, `p:sldSz`), and the lift-time sites that do fire
/// mid-shape deliberately do not carry a shape identity (threading one
/// through every emission site would restructure the whole lift pass for
/// a field DX-INV-2 does not demand here). The same part-level-identity
/// reading [`map_broken_reference`]'s own doc comment already applies to
/// its own non-shape diagnostic. `slide` is the caller's own attribution:
/// the real slide number for per-slide lift/timing diagnostics, the
/// `slide_of_part` lookup (0 = document-level when absent, Appendix E's
/// own convention) for package-open ones.
///
/// Severity is fixed `info` (Appendix E's "Severity policy rationale":
/// "the producer's bug, absorbed safely; escalation would punish the
/// wrong party"); no `hint` (the "Class quick-reference" card lists
/// `invalid-value`'s hint action as `none`); no `geometry` (no rect
/// exists for a non-shape anomaly -- same `None` posture
/// [`map_broken_reference`]/[`map_duplicate_id`] already take).
fn map_invalid_value(
    part: &str,
    attr: &str,
    raw: &str,
    handling: InvalidValueHandling,
    clamped_to: Option<&str>,
    message: &str,
    slide: u32,
) -> Diagnostic {
    let object_id = ObjectId::derive_part(part);
    let mut detail = vec![
        ("attr".to_string(), JsonValue::str(attr)),
        ("raw".to_string(), JsonValue::str(cap_raw_256(raw))),
        ("handling".to_string(), JsonValue::str(handling.as_str())),
    ];
    if let Some(clamped_to) = clamped_to {
        detail.push(("clamped_to".to_string(), JsonValue::str(clamped_to)));
    }
    Diagnostic::new(
        DiagnosticClass::InvalidValue,
        Severity::Info,
        slide,
        object_id,
        None,
        message,
    )
    .with_detail(detail)
}

/// The `unsupported-feature` registry row's `p:animEffect@filter`
/// sub-case (spec06.tex: "construct carried opaque/approximated (...
/// SPEC-08 AC-REQ-4/6)"). `xenon_anim::node::classify_anim_effect`
/// already decides, per `p:animEffect`, whether its `filter` base name
/// falls inside `effects_set_v0`; this function walks the compiled
/// timing tree [`verify_package_cancellable`] gets from
/// [`compile_timing`] and re-reports every [`EffectClassification::
/// Opaque`] leaf as a real [`DiagnosticClass::UnsupportedFeature`]
/// record here, the same "detection site is upstream, reporting
/// contract lives here" split [`map_broken_reference`]'s own doc
/// comment documents for `broken-reference`.
///
/// A behavior whose target `p:spTgt@spid` did not resolve (`target ==
/// None` -- `xenon_anim` already pushed its own `BrokenTarget`
/// diagnostic for that, which this pass does not duplicate: the sibling
/// [`map_anim_broken_target`] pass at the same call site reports that
/// fact under its own class, `broken-reference`, exactly once) is
/// skipped outright: DX-INV-2 requires every diagnostic be addressable
/// by a real [`ObjectId`], and there is no real one to fabricate here.
///
/// Only `p:animEffect` behaviors are in scope (`classification` is
/// `None` for every other behavior kind -- `set`/`anim`/`animMotion`/
/// `animRot`/`animScale`/`cmd`/`audio`/`video` -- so those never match
/// here); `p:excl`-as-`p:par` folding and unmapped `p:childTnLst`
/// elements are `xenon_anim`'s own, separate `UnsupportedFeature`
/// emissions and are out of this function's scope by construction (its
/// match only ever looks at [`TimingNode::Behavior`]).
fn collect_unsupported_anim_effects(
    node: &TimingNode,
    slide_number: u32,
    out: &mut Vec<Diagnostic>,
) {
    match node {
        TimingNode::Container(container) => {
            for child in &container.children {
                collect_unsupported_anim_effects(child, slide_number, out);
            }
        }
        TimingNode::Behavior(behavior) => {
            if let (Some(EffectClassification::Opaque { reason }), Some(object_id)) =
                (&behavior.classification, behavior.target)
            {
                out.push(Diagnostic::new(
                    DiagnosticClass::UnsupportedFeature,
                    Severity::Info,
                    slide_number,
                    object_id,
                    None,
                    reason.clone(),
                ));
            }
        }
        TimingNode::Unmapped { .. } => {}
    }
}

/// SPEC-01's own "Edge cases (normative outcomes)" table (`specs/
/// spec01.tex`: "GraphicFrame with unknown graphic URI -> framed; internals
/// opaque -> unsupported-feature info / DM-REQ-8") and SPEC-17's own
/// asset-class table's "Charts/SmartArt" row (`specs/spec17.tex`: "framed
/// placeholder / verbatim / unsupported-feature info") jointly require
/// this: every `GraphicFrame`
/// [`crate::shape_kind::slide_unrecognized_graphic_frames`] names (a
/// well-formed graphic URI that is none of this codebase's own table/OLE/
/// diagram kinds -- overwhelmingly a chart in real decks, since those are
/// this codebase's only other three recognized kinds) earns exactly one
/// `unsupported-feature` info record here, addressed to the frame's own
/// resolved bounds. Before this function, zero `DiagnosticClass::
/// UnsupportedFeature` emission anywhere in this codebase ever named a
/// `GraphicFrame` (grepped fresh against this exact commit): a chart or
/// other unrecognized graphic frame resolved geometry and round-tripped
/// silently, with no report-side trail distinguishing it from a modeled
/// table.
///
/// **`feature` detail shape -- a documented judgment call.** No row of
/// SPEC-17's own "Diagnostics binding (per class)" table pins an exact
/// `feature` string for this sub-case (its rows cover the media/metafile/
/// font sub-cases only); Appendix E's own closed `unsupported-feature.
/// feature` namespace list (`media:*`/`text:*`/`geom:*`/`anim:*`) predates
/// `GraphicFrame` classification entirely and names no `graphic:*` prefix
/// either. This function follows the exact precedent
/// [`collect_media_poster_diagnostics`] already set for the identical
/// shape of open question (its own `"metafile:emf"`/`"raster:unrecognized"`
/// pair): name the sub-kind (`"graphic:chart"`) when the code can verify
/// it without decoding anything -- the URI matches
/// [`CHART_GRAPHIC_DATA_URI`], a real, ECMA-376-registered string, not a
/// guess -- and fall back to `"graphic:unrecognized"` when it cannot,
/// rather than fabricating a sub-kind name the authored URI does not
/// actually support.
///
/// **Deliberately does not cover OLE or diagram frames**, even though
/// SPEC-17's own table lists an identical "unsupported-feature info"
/// requirement for its "OLE/embedded objects" row too -- see
/// [`crate::shape_kind::slide_unrecognized_graphic_frames`]'s own doc
/// comment for exactly why both are excluded from that function's
/// classification (and therefore never reach this one): both already have
/// independently-shipped, more specific paint carve-outs this pass
/// deliberately does not disturb.
///
/// A frame absent from `rects` (no resolvable own-level `a:xfrm`) is
/// skipped, matching every other geometry-carrying detector in this module
/// (DX-INV-2: a diagnostic must be addressable by ObjectId + EMU geometry,
/// and there is no real bounds to report otherwise).
fn collect_graphic_frame_diagnostics(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    slide_number: u32,
    out: &mut Vec<Diagnostic>,
) {
    for (object_id, uri) in slide_unrecognized_graphic_frames(tree) {
        let feature = if uri == CHART_GRAPHIC_DATA_URI {
            "graphic:chart"
        } else {
            "graphic:unrecognized"
        };
        let Some(rect) = rects.iter().find(|r| r.id == object_id) else {
            continue;
        };
        let geometry = GeometryEmu {
            x: rect.off_x,
            y: rect.off_y,
            cx: rect.ext_cx,
            cy: rect.ext_cy,
        };
        out.push(
            Diagnostic::new(
                DiagnosticClass::UnsupportedFeature,
                Severity::Info,
                slide_number,
                object_id,
                Some(geometry),
                format!(
                    "graphic frame present-but-opaque: {feature} -- this reader does not \
                     decompose its internals into typed content; the frame's own bounds \
                     still resolve and its bytes still round-trip verbatim"
                ),
            )
            .with_detail(vec![("feature".to_string(), JsonValue::str(feature))]),
        );
    }
}

/// `xenon_model::tree::GraphicFrame::table`'s own doc comment
/// (`crates/xenon-model/src/tree.rs`) already promises that its field is
/// `None` "in three cases, deliberately not distinguished by this field
/// alone (a diagnostic, not a richer enum, marks the difference)". Before
/// this function, that promise was unmet for the two genuinely anomalous
/// cases -- see [`slide_malformed_table_frame_ids`]'s own doc comment for
/// exactly which two, and why the third (a chart/SmartArt/OLE frame,
/// which legitimately has no `a:tbl` at all) is deliberately excluded from
/// its classification and therefore never reaches this collector. Same
/// "recognized, well-formed URI, malformed own content" registry row as
/// [`collect_graphic_frame_diagnostics`]'s own case is "well-formed URI,
/// unrecognized kind" -- a deliberately separate function (rather than
/// folded into that one) since that one's own doc comment scopes itself
/// explicitly to the unrecognized-URI case, and its own test suite was
/// written expecting exactly that scope.
///
/// One `unsupported-feature` info record per malformed frame, addressed to
/// the frame's own resolved bounds -- same shape, severity, and
/// rects-lookup-skip-if-absent posture (DX-INV-2) as
/// [`collect_graphic_frame_diagnostics`]'s own loop.
fn collect_malformed_table_diagnostics(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    slide_number: u32,
    out: &mut Vec<Diagnostic>,
) {
    for object_id in slide_malformed_table_frame_ids(tree) {
        let Some(rect) = rects.iter().find(|r| r.id == object_id) else {
            continue;
        };
        let geometry = GeometryEmu {
            x: rect.off_x,
            y: rect.off_y,
            cx: rect.ext_cx,
            cy: rect.ext_cy,
        };
        let feature = "graphic:table-malformed";
        out.push(
            Diagnostic::new(
                DiagnosticClass::UnsupportedFeature,
                Severity::Info,
                slide_number,
                object_id,
                Some(geometry),
                format!(
                    "graphic frame present-but-opaque: {feature} -- this frame's own \
                     a:graphicData@uri names a DrawingML table, but its a:tbl subtree has no \
                     parseable grid (missing entirely, or a:tblGrid with zero a:gridCol \
                     entries); the frame's own bounds still resolve and its bytes still \
                     round-trip verbatim"
                ),
            )
            .with_detail(vec![("feature".to_string(), JsonValue::str(feature))]),
        );
    }
}

/// The `unsupported-feature` registry row's SPEC-05 RN-REQ-1a/1b / SPEC-17
/// MEDIA-REQ-3 "poster honesty" sub-case -- the one this module's own
/// top-of-file doc comment previously named as untouched
/// ("the ... SPEC-05 RN-REQ-1a/1b image-poster sub-case are not touched by
/// this round at all -- no detector for ... exists yet"). A `p:pic` (or a
/// plain shape's own direct `a:blipFill`) whose raw image bytes either
/// recognize as an EMF/WMF metafile container **or recognize as nothing
/// at all** is exactly the pair of cases
/// `xenon_raster::render::paint_scene` actually paints a placeholder for
/// (`crate::placeholder::metafile_placeholder`'s deterministic hatch and
/// `crate::placeholder::unrecognized_raster_placeholder`'s deterministic
/// generic tile respectively, reached through
/// [`xenon_raster::render::classify_image_bytes`]'s own `Metafile` and
/// `Unrecognized` arms -- see that function's own doc comment for why it
/// is a thin, drift-guarded wrapper around the *exact* dispatch
/// `paint_scene`'s own per-shape decode already runs, not a second,
/// independently-derived copy of that decision) instead of leaving the
/// shape's interior blank. Before this collector (and before its
/// `Unrecognized` arm below, added alongside the raster dispatch's own
/// final placeholder arm), a rendered frame could show either
/// placeholder with zero diagnostic trail naming it -- this closes that
/// gap for both.
///
/// `images` is [`crate::image::resolve_slide_images`]'s own already-
/// resolved `(ObjectId, raw bytes, ImageCrop)` list -- the identical
/// per-shape raw bytes `xenon_raster::render::paint_scene`'s own `images`
/// parameter would receive were this slide actually rendered, so this
/// detector asks exactly the question the raster layer would answer,
/// without running the raster backend at all (no `TinySkiaBackend`, no
/// pixel buffer, no scale/background/fills -- only the byte
/// classification [`xenon_raster::render::classify_image_bytes`] already
/// does in one small, pure, public step).
///
/// A shape whose bytes classify [`ImageBytesClass::Unrecognized`] **also
/// emits** (a deliberate change from this collector's first landing,
/// which skipped that class): spec17.tex's own "Diagnostics binding"
/// completeness rule is "every poster placeholder in a rendered frame
/// corresponds to exactly one unsupported-feature diagnostic", and since
/// `xenon_raster::render`'s decode dispatch gained its unconditional
/// final arm (`crate::placeholder::unrecognized_raster_placeholder`, the
/// RN-REQ-1b "bounded placeholder w/ correct rect + label" for the raster
/// class's undecoded remainder -- BMP/TIFF/WebP, truncated/corrupt bytes
/// of any format), an unrecognized-raster `p:pic` now paints a real
/// placeholder in every rendered frame. Back when that class painted
/// nothing, emitting here would have over-reported relative to the frame;
/// now *not* emitting would under-report the same bijection from the
/// other side. Only a shape whose bytes classify
/// [`ImageBytesClass::Decoded`] still emits nothing -- a real decode is
/// not a placeholder, and MEDIA-REQ-3 marks only the
/// present-but-not-rendered case.
///
/// A shape absent from `rects` (no resolvable `a:xfrm` at this shape's own
/// level -- [`resolve_shape_rects`]'s documented boundary,
/// [`run_geometry_detectors`]'s own doc comment states the identical
/// scope note for the same reason) is skipped outright: MEDIA-REQ-3 itself
/// asks for "class **and bounds**" -- there is no real bounds to report
/// for such a shape, so no diagnostic is fabricated with one missing,
/// matching DX-INV-2's "every diagnostic addressable by ObjectId + EMU
/// geometry" posture every other geometry-carrying detector in this module
/// already follows.
///
/// `detail`'s `feature` key/value shape for the metafile sub-case
/// (`"metafile:emf"`/`"metafile:wmf"`) follows spec17.tex's own
/// "Diagnostics binding (per class)" table row verbatim ("metafile
/// present -> unsupported-feature info -> `feature:"metafile:emf|wmf"`"),
/// the one place this workspace's specs pin an exact detail-field shape
/// for this registry row's own sub-cases. The unrecognized-raster
/// sub-case's `"raster:unrecognized"` is a documented judgment call, not
/// a verbatim spec quote: the binding table's only other candidate row
/// ("poster rendered for class X -> `feature:"media:X"`") and the
/// metafile row use two different grammars, and one collector emitting
/// both (`"media:raster"` next to `"metafile:emf"`) would force every
/// report consumer to parse two shapes for one registry sub-case family
/// -- so the new sub-case follows the grammar of the sibling this same
/// collector already shipped, pinned by e2e tests and the coverage grid:
/// `<class>:<sub-kind>`, class `raster`, sub-kind `unrecognized`.
/// Deliberately NOT a sub-format name (`raster:bmp` etc.): spec17.tex's
/// own "Edge cases" section rules pixel-content sniffing out, and
/// [`classify_image_bytes`] genuinely cannot tell BMP from TIFF from
/// garbage -- naming one would fabricate certainty the code does not
/// have (the identical reasoning behind the raster placeholder's own
/// generic "IMG" label, `xenon_raster::placeholder::
/// unrecognized_raster_placeholder`'s doc comments).
fn collect_media_poster_diagnostics(
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    rects: &[ResolvedRect],
    slide_number: u32,
    out: &mut Vec<Diagnostic>,
) {
    for (object_id, raw_bytes, _crop) in images {
        let (feature, message) = match classify_image_bytes(raw_bytes) {
            // A real decode is not a placeholder; nothing to mark.
            ImageBytesClass::Decoded => continue,
            ImageBytesClass::Metafile(kind) => {
                let feature = match kind {
                    MetafileKind::Emf => "metafile:emf",
                    MetafileKind::Wmf => "metafile:wmf",
                };
                (
                    feature,
                    format!(
                        "media instance present-but-not-rendered: {feature} recognized; \
                         the deterministic metafile placeholder painted instead of a real decode"
                    ),
                )
            }
            ImageBytesClass::Unrecognized => {
                let feature = "raster:unrecognized";
                (
                    feature,
                    format!(
                        "media instance present-but-not-rendered: {feature} -- no shipped \
                         decoder or container sniff recognized these image bytes; the \
                         deterministic generic raster placeholder painted instead of a real decode"
                    ),
                )
            }
        };
        let Some(rect) = rects.iter().find(|r| r.id == *object_id) else {
            continue;
        };
        let geometry = GeometryEmu {
            x: rect.off_x,
            y: rect.off_y,
            cx: rect.ext_cx,
            cy: rect.ext_cy,
        };
        out.push(
            Diagnostic::new(
                DiagnosticClass::UnsupportedFeature,
                Severity::Info,
                slide_number,
                *object_id,
                Some(geometry),
                message,
            )
            .with_detail(vec![("feature".to_string(), JsonValue::str(feature))]),
        );
    }
}

/// The per-shape facts the two geometry detectors need but
/// `xenon-layout`'s [`ResolvedRect`] does not carry -- everything that
/// requires reading the *lifted model* rather than the resolved geometry.
/// Collected by [`collect_shape_facts`] in one walk and joined onto the
/// rects by [`ObjectId`], rather than re-implementing
/// `resolve_shape_rects`' own group-flatten traversal a second time and
/// risking the two walks drifting out of step.
#[derive(Debug, Clone)]
struct ShapeFacts {
    /// DX-A4's `text_bearing_shapes(slide)` filter: this shape has a
    /// `p:txBody` with at least one run carrying non-empty text.
    text_bearing: bool,
    /// DX-REQ-11's "content-bearing" filter -- the eligibility test for
    /// being the *lower* (occluded) shape of a collision pair.
    content_bearing: bool,
    /// DX-A2's `opacity_of(upper)` classification, for when this shape is
    /// the *upper* shape of a pair.
    opacity: Opacity,
    /// `a:pPr@rtl` of the shape's first paragraph that declares it, for
    /// DX-A4's "leading edge in paragraph direction" within-band sort.
    rtl: bool,
    /// This shape's full text content, concatenated across every run of
    /// every paragraph in document order -- the unsupported-script
    /// detector's own input (`xenon_verify::unsupported_script::
    /// TextShape::text`). Empty for a shape with no `p:txBody` and for
    /// every non-text-bearing shape (`p:pic`/`p:graphicFrame`), matching
    /// [`shape_has_text`]'s own emptiness rule so `text_bearing` and
    /// "this string is non-empty" never disagree.
    text: String,
}

/// Whether a lifted `p:txBody` carries any run with non-empty text.
///
/// Emptiness matters: a `p:sp` whose `p:txBody` holds only an
/// `a:endParaRPr` (PowerPoint writes one on every shape it touches, and
/// three of the five `00_smoke` fixtures have exactly that) is not a
/// text-bearing shape in DX-A4's sense -- there is no reading order to
/// contribute to and nothing for an occluder to hide.
fn shape_has_text(shape: &Shape) -> bool {
    shape.body.as_ref().is_some_and(|body| {
        body.paragraphs
            .iter()
            .any(|p| p.runs.iter().any(|r| !r.text.is_empty()))
    })
}

/// This shape's full text content, concatenated across every run of every
/// paragraph in document order -- [`ShapeFacts::text`]'s own source.
/// Paragraph boundaries are not represented by any separator: the
/// unsupported-script detector only cares which scripts are present, and
/// no supported/unsupported script boundary can ever fall on a
/// paragraph-break character itself, so concatenating verbatim (the same
/// choice `xenon_layout::segment::segment_text`'s own doc comment makes
/// for line-breaking, for the analogous reason) loses nothing this
/// detector reads.
fn shape_text(shape: &Shape) -> String {
    shape.body.as_ref().map_or_else(String::new, |body| {
        body.paragraphs
            .iter()
            .flat_map(|p| p.runs.iter())
            .map(|r| r.text.as_str())
            .collect()
    })
}

/// The first `a:pPr@rtl` any paragraph of this shape declares, defaulting
/// to `false` (LTR).
///
/// "The first that declares it" rather than "the first paragraph's":
/// `rtl` is `Option<bool>` precisely because absent and `0` are different
/// authored states, and a shape whose opening paragraph omits `@rtl`
/// while its body paragraphs set it is a real authoring shape. A shape
/// with genuinely mixed directions gets its first declared one -- a
/// documented simplification, not a resolution rule: DX-A4's within-band
/// sort takes one direction per *shape*, so there is no per-paragraph
/// answer to give it.
fn shape_rtl(shape: &Shape) -> bool {
    shape
        .body
        .as_ref()
        .and_then(|body| {
            body.paragraphs
                .iter()
                .find_map(|p| p.props.as_ref().and_then(|pr| pr.rtl))
        })
        .unwrap_or(false)
}

/// DX-A2's `opacity_of(shape)`, decided from the shape's own directly
/// authored `p:spPr` fill choice **and nothing else** -- the registry's
/// own "decided *without media decoding*" constraint, taken at its word.
///
/// The mapping, and why each arm is the arm it is:
///
/// * `a:noFill` -> [`Opacity::KnownTransparent`]. The one case the
///   authored XML settles outright.
/// * `a:solidFill` with no alpha transform child (`a:alpha`,
///   `a:alphaMod`, `a:alphaOff`) anywhere in its own span ->
///   [`Opacity::KnownOpaque`]. This is the registry's own first opaque
///   case, "solid fill alpha 100%": a solid fill with no alpha op *is*
///   alpha 100%, since ECMA's default alpha is fully opaque.
/// * `a:solidFill` that *does* carry an alpha op -> [`Opacity::Unknown`].
///   Evaluating the op chain to a final alpha is real work
///   `xenon_layout::color` already implements, but wiring the theme/
///   `clrMap` base-color resolution needed to run it belongs to the
///   contrast detector's slice, not this one. Declaring the uncertainty
///   is the spec's own sanctioned outcome; guessing "still opaque"
///   would not be.
/// * `a:blipFill` -> [`Opacity::Unknown`]. The registry's *second*
///   opaque case is "a picture whose header declares no transparency
///   (JPEG always opaque; PNG opaque iff color type lacks alpha and no
///   tRNS; GIF opaque iff no transparency flag)". That header sniffer is
///   not implemented in this workspace (a grep for `tRNS` outside
///   `xenon-raster`'s full PNG decoder finds nothing), so a picture fill
///   is exactly the registry's own `unknown` -- "undecodable header".
/// * `a:gradFill` / `a:pattFill` / `a:grpFill` -> [`Opacity::Unknown`].
///   None is decidable from the fill element alone.
/// * **no direct fill child at all** -> [`Opacity::Unknown`]. The fill
///   then comes from `p:style/a:fillRef` or from the placeholder's
///   layout/master chain, neither of which this pass resolves. This is
///   the common case on real placeholder shapes, so it is also the main
///   reason a real deck's collision findings land at `info`: the
///   detector says "these overlap and I could not decide whether the
///   top one paints", which is true, rather than asserting a defect.
fn shape_opacity(shape: &Shape) -> Opacity {
    let Some(sp_pr) = shape.sp_pr.as_ref() else {
        return Opacity::Unknown;
    };
    for entry in sp_pr.unknown.entries() {
        match element_local_name(&entry.bytes) {
            Some(b"noFill") => return Opacity::KnownTransparent,
            Some(b"solidFill") => {
                let has_alpha_op = [
                    b"<a:alpha".as_slice(),
                    b"<a:alphaMod".as_slice(),
                    b"<a:alphaOff".as_slice(),
                ]
                .iter()
                .any(|needle| {
                    entry
                        .bytes
                        .windows(needle.len())
                        .any(|window| window == *needle)
                });
                return if has_alpha_op {
                    Opacity::Unknown
                } else {
                    Opacity::KnownOpaque
                };
            }
            Some(b"gradFill" | b"blipFill" | b"pattFill" | b"grpFill") => return Opacity::Unknown,
            _ => {}
        }
    }
    Opacity::Unknown
}

/// Walk a lifted shape tree (groups included, at any depth) collecting
/// [`ShapeFacts`] per [`ObjectId`].
///
/// **`p:grpSp` nodes are deliberately absent from the result**, which is
/// what excludes them from both detectors downstream (the join below
/// drops any rect with no facts entry). A group's resolved rect is the
/// bounding box of its children, not a painted surface: counting it as a
/// collision victim would double-count whatever its children already
/// report, and counting it as an occluder would flag its own children as
/// occluded by their parent. Its children are still walked and still
/// carry their own facts, so nothing is lost -- only the phantom
/// container rect is.
///
/// `p:pic` and `p:graphicFrame` are content-bearing by construction (an
/// image, a table, a chart -- all things a viewer loses when covered) and
/// never text-bearing here: `p:pic` has no `p:txBody` in the lifted model
/// at all, and `p:graphicFrame`'s text (a table's cell text) lives inside
/// its opaque `a:graphic` payload, which this workspace does not lift into
/// paragraphs.
fn collect_shape_facts(tree: &ShapeTree) -> BTreeMap<ObjectId, ShapeFacts> {
    fn walk(nodes: &[ShapeNode], out: &mut BTreeMap<ObjectId, ShapeFacts>) {
        for node in nodes {
            match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                    let text_bearing = shape_has_text(s);
                    out.entry(s.id).or_insert(ShapeFacts {
                        text_bearing,
                        content_bearing: text_bearing,
                        opacity: shape_opacity(s),
                        rtl: shape_rtl(s),
                        text: shape_text(s),
                    });
                }
                ShapeNode::Picture(p) => {
                    out.entry(p.id).or_insert(ShapeFacts {
                        text_bearing: false,
                        content_bearing: true,
                        // A picture paints its image, whose transparency
                        // is a header fact this slice does not read --
                        // see `shape_opacity`'s own `a:blipFill` arm.
                        opacity: Opacity::Unknown,
                        rtl: false,
                        text: String::new(),
                    });
                }
                ShapeNode::GraphicFrame(gf) => {
                    out.entry(gf.id).or_insert(ShapeFacts {
                        text_bearing: false,
                        content_bearing: true,
                        opacity: Opacity::Unknown,
                        rtl: false,
                        text: String::new(),
                    });
                }
                ShapeNode::Group(g) => walk(&g.children, out),
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&tree.shapes, &mut out);
    out
}

/// Run `collision`, `reading-order`, and `unsupported-script` over one
/// slide's already-resolved rects, appending their findings to
/// `diagnostics`. (`unsupported-script` is not itself a *geometry*
/// detector -- it never inspects a rect's own numbers -- but it shares
/// this exact per-shape join and per-slide call site, so it lives here
/// rather than duplicating the join.)
///
/// The join: `rects` is `resolve_shape_rects`' output, already in
/// document = z = attachment order, and `facts` is keyed by the same
/// [`ObjectId`] the rects carry. A rect with no facts entry is dropped --
/// which is exactly the `p:grpSp` exclusion [`collect_shape_facts`]
/// documents, and (harmlessly) any future node kind that gains a rect
/// before it gains facts.
///
/// **The inherited scope boundary, stated plainly**: `resolve_shape_rects`
/// only yields a rect for a shape that has its own `a:xfrm`
/// (`xenon-layout::geometry`'s own module doc: shapes with no `a:xfrm`
/// "are skipped rather than placed at a fabricated origin"). Placeholder
/// shapes that inherit their box from the layout/master chain therefore
/// reach neither detector here. That is the same boundary
/// [`detect_off_slide`]'s existing call site already lives with, not a
/// new one -- `corpus/00_smoke/one-title.pptx`'s single title placeholder
/// is precisely such a shape, and this is why that fixture stays clean.
///
/// **This round's own addition: `checks` honored per class.** `checks` is
/// App L C.6.4's own already-validated, already-parsed filter
/// ([`wants`]'s own doc comment); each of the three classes here is gated
/// independently on its own [`wants`] check, so a caller who asked for
/// only `collision` gets exactly the `CollisionShape` list built and
/// [`detect_collision`] run -- `reading-order`'s and `unsupported-script`'s
/// own input assembly is skipped outright, not merely their findings
/// discarded after the fact. [`collect_shape_facts`]'s own walk still runs
/// once regardless (all three classes that might want it share the one
/// result, and a fourth caller state -- "none of the three wanted" -- is
/// not worth a fourth branch to special-case away).
fn run_geometry_detectors(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    slide_number: u32,
    checks: Option<&[DiagnosticClass]>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let facts = collect_shape_facts(tree);

    if wants(checks, DiagnosticClass::Collision) {
        let collision_shapes: Vec<CollisionShape> = rects
            .iter()
            .filter_map(|rect| {
                facts.get(&rect.id).map(|f| CollisionShape {
                    rect: *rect,
                    content_bearing: f.content_bearing,
                    opacity: f.opacity,
                })
            })
            .collect();
        diagnostics.extend(detect_collision(&collision_shapes, slide_number));
    }

    if wants(checks, DiagnosticClass::ReadingOrder) {
        let reading_order_shapes: Vec<ReadingOrderShape> = rects
            .iter()
            .filter_map(|rect| {
                facts
                    .get(&rect.id)
                    .filter(|f| f.text_bearing)
                    .map(|f| ReadingOrderShape {
                        rect: *rect,
                        rtl: f.rtl,
                    })
            })
            .collect();
        diagnostics.extend(detect_reading_order(&reading_order_shapes, slide_number));
    }

    if wants(checks, DiagnosticClass::UnsupportedScript) {
        let unsupported_script_shapes: Vec<TextShape> = rects
            .iter()
            .filter_map(|rect| {
                facts
                    .get(&rect.id)
                    .filter(|f| f.text_bearing)
                    .map(|f| TextShape {
                        rect: *rect,
                        text: f.text.clone(),
                    })
            })
            .collect();
        diagnostics.extend(detect_unsupported_script(
            &unsupported_script_shapes,
            slide_number,
        ));
    }
}

// --------------------------------------------------------- contrast (DX-A3)

/// Relationship-type URI suffixes IO-A1's edges use to find a slide's own
/// layout/master/theme chain -- the identical literals `crate::render`'s
/// own private `SLIDE_LAYOUT_REL_SUFFIX`/`SLIDE_MASTER_REL_SUFFIX`/
/// `THEME_REL_SUFFIX` already declare. Duplicated here rather than
/// imported: those constants (and [`find_rel_target`]'s own original) are
/// module-private to `render.rs`, which this round cannot edit to make
/// them `pub(crate)` -- see [`find_rel_target`]'s own doc comment for the
/// full "cannot cross this module boundary" reasoning.
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";
/// See [`SLIDE_LAYOUT_REL_SUFFIX`].
const SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";
/// See [`SLIDE_LAYOUT_REL_SUFFIX`].
const THEME_REL_SUFFIX: &str = "/theme";

/// The target part name of the first edge from `source` whose relationship
/// `Type` URI ends with `suffix` and that actually navigates
/// (`RelEdge::navigable_target` -- dangling/self-loop/external excluded).
///
/// A deliberate duplicate of `crate::render`'s own private function of the
/// identical name and behavior, not a new algorithm: `render.rs` is this
/// round's own explicitly out-of-bounds file (a concurrent session owns
/// its hot edits this round), so its private `find_rel_target` cannot be
/// promoted to `pub(crate)` and imported here even though the two call
/// sites want the exact same lookup. The same "duplicated rather than
/// reused because the original is a different module's private
/// implementation detail this module cannot import" posture
/// `xenon_verify::contrast`'s own `LINEARIZE_LUT` doc comment already
/// documents for an analogous cross-*crate* case.
fn find_rel_target(package: &Package, source: &str, suffix: &str) -> Option<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
        .and_then(|e| e.navigable_target())
        .map(String::from)
}

/// One shape's own DX-REQ-15 "shape fill" layer: its direct `p:spPr`
/// fill child, classified and resolved against the slide's real theme --
/// the [`BackgroundFill`] analog of [`shape_opacity`]'s identical
/// element-scan (same [`element_local_name`]-over-`sp_pr.unknown.entries()`
/// idiom), except this function resolves an actual color/gradient rather
/// than only an opaque/transparent/unknown tri-state, since DX-A3's walk
/// needs a color to score against, not just a paint-or-not verdict.
///
/// * `a:noFill`, or no direct fill child at all (the common placeholder
///   case, same as [`shape_opacity`]'s own final `Unknown` arm) ->
///   [`BackgroundFill::None`] -- DX-REQ-15's walk falls through to the
///   next lower layer either way.
/// * `a:solidFill` -> [`resolve_shape_fill_full`] (direct color, full
///   LR-A2 transform chain, then `p:style/a:fillRef` style-matrix
///   indirection) -- [`BackgroundFill::Solid`] on success, else
///   [`BackgroundFill::None`] (an unresolvable base, e.g. an unmapped
///   `schemeClr` slot, degrades to "no opaque color found here", never a
///   fabricated one).
/// * `a:gradFill` -> [`resolve_shape_gradient_fill`] (direct-fill stops
///   only, no style-matrix tier -- DX-REQ-15's own gradient-mean rule
///   only needs concrete stop colors, not a style-ref indirection this
///   slice has no other need to resolve) -> [`BackgroundFill::Gradient`]
///   on success, else `None` (fewer than one resolvable stop).
/// * `a:blipFill` -> [`BackgroundFill::Image`] (always abstains --
///   [`crate::verify::run_geometry_detectors`]'s own DX-A2 opacity
///   classifier takes the identical "picture header not sniffed" stance).
/// * `a:pattFill` -> [`BackgroundFill::Pattern`] (always abstains).
/// * `a:grpFill` -> [`BackgroundFill::None`]. A real, named scope gap:
///   DX-REQ-15's walk order has a *group fill* tier between "shape fill"
///   and "slide background", which this function does not resolve (it
///   only ever sees one shape at a time, with no parent-group context
///   threaded in) -- the same "not yet, honestly absent" narrowing
///   `crate::theme::collect_fills`'s own `parent_group_fill` doc comment
///   already takes for the identical tier. A `grpFill` shape's own
///   background layer therefore falls straight through to the slide
///   background here, same as `noFill`.
fn shape_background_fill(
    shape: &Shape,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> BackgroundFill {
    let Some(sp_pr) = shape.sp_pr.as_ref() else {
        return BackgroundFill::None;
    };
    for entry in sp_pr.unknown.entries() {
        match element_local_name(&entry.bytes) {
            Some(b"noFill") => return BackgroundFill::None,
            Some(b"solidFill") => {
                return resolve_shape_fill_full(
                    &shape.unknown,
                    &sp_pr.unknown,
                    theme_tree,
                    clr_map,
                    scheme,
                    None,
                )
                .map_or(BackgroundFill::None, BackgroundFill::Solid);
            }
            Some(b"gradFill") => {
                return resolve_shape_gradient_fill(&sp_pr.unknown, clr_map, scheme)
                    .map_or(BackgroundFill::None, |g| BackgroundFill::Gradient(g.stops));
            }
            Some(b"blipFill") => return BackgroundFill::Image,
            Some(b"pattFill") => return BackgroundFill::Pattern,
            Some(b"grpFill") => return BackgroundFill::None,
            _ => {}
        }
    }
    BackgroundFill::None
}

/// [`shape_background_fill`] over every shape in `tree` (groups included,
/// at any depth -- the same walk shape [`collect_shape_facts`] already
/// uses, minus the group/picture/graphicFrame exclusions that function's
/// own doc comment explains: a `p:pic`/`p:graphicFrame` never owns a text
/// run, so it never needs a background-fill entry here, and a `p:grpSp`
/// node itself paints nothing of its own).
fn collect_shape_background_fills(
    tree: &ShapeTree,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> BTreeMap<ObjectId, BackgroundFill> {
    fn walk(
        nodes: &[ShapeNode],
        theme_tree: Option<&RawTree>,
        clr_map: &ClrMap,
        scheme: &ColorScheme,
        out: &mut BTreeMap<ObjectId, BackgroundFill>,
    ) {
        for node in nodes {
            match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                    out.entry(s.id)
                        .or_insert_with(|| shape_background_fill(s, theme_tree, clr_map, scheme));
                }
                ShapeNode::Group(g) => walk(&g.children, theme_tree, clr_map, scheme, out),
                ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&tree.shapes, theme_tree, clr_map, scheme, &mut out);
    out
}

/// Assemble one [`ContrastRun`] per real, non-empty text run on this
/// slide -- DX-A3's own real input, built entirely from already-real
/// resolvers this crate ships (see this module's own top-of-file doc
/// comment for the full accounting of which resolver supplies which
/// field).
///
/// A run whose text is `""` (an `a:br` line-break run, or a shape with
/// only an `a:endParaRPr`, which never reaches [`resolve_slide_text_runs`]
/// at all) is skipped -- there is no rendered glyph for DX-A3 to score.
/// A run whose owning shape has no entry in `rects` (no `a:xfrm` of its
/// own -- [`run_geometry_detectors`]'s own doc comment names the identical
/// boundary for collision/reading-order) is also skipped, for the same
/// reason: no real, resolved rect to attach the finding to, and DX-INV-2
/// forbids fabricating one.
///
/// `background` is always exactly two layers: this run's own shape's
/// direct fill ([`shape_background_fill`]), then `slide_bg` (this slide's
/// own total, always-resolves [`resolve_slide_background`] result) --
/// DX-REQ-15's walk order with the group-fill tier omitted (see
/// [`shape_background_fill`]'s own doc comment). `gradient_span` is
/// `(0, 100_000)` throughout -- the whole-gradient default
/// [`ContrastRun::gradient_span`]'s own doc comment names as safe absent
/// finer per-run axis geometry, which this crate does not compute.
fn collect_contrast_runs(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    slide_bg: ResolvedColor,
) -> Vec<ContrastRun> {
    let rect_by_id: BTreeMap<ObjectId, ResolvedRect> = rects.iter().map(|r| (r.id, *r)).collect();
    let shape_fills = collect_shape_background_fills(tree, theme_tree, clr_map, scheme);
    let bold_by_key: BTreeMap<(ObjectId, u32, u32), bool> =
        resolve_slide_run_styles(tree, &FontScheme::default())
            .into_iter()
            .map(|s| ((s.shape_id, s.paragraph_index, s.run_index), s.bold))
            .collect();

    resolve_slide_text_runs(tree, clr_map, scheme)
        .into_iter()
        .filter(|r| !r.text.is_empty())
        .filter_map(|r| {
            let rect = rect_by_id.get(&r.shape_id).copied()?;
            let bold = bold_by_key
                .get(&(r.shape_id, r.paragraph_index, r.run_index))
                .copied()
                .unwrap_or(false);
            let shape_fill = shape_fills
                .get(&r.shape_id)
                .cloned()
                .unwrap_or(BackgroundFill::None);
            Some(ContrastRun {
                rect,
                color: r.color,
                size_centipt: i64::from(r.sz_centipt),
                bold,
                background: vec![shape_fill, BackgroundFill::Solid(slide_bg)],
                gradient_span: (0, 100_000),
            })
        })
        .collect()
}

// ------------------------------------------- font-substitution (spec06.tex:24)

/// SPEC-06's font-substitution diagnostic (DX class registry row:
/// "any LR-A4 outcome $\neq$ step-1/2 exact match", `specs/spec06.tex:24`;
/// detail dictionary `appendix/appE.tex:352-353`). A real detector, not an
/// upstream mapping pass — the same "detection site and reporting
/// contract both live here" shape [`detect_placeholder_orphans`] already
/// takes, over data this crate's own font-resolution module
/// ([`crate::fonts::typeface_substitution`]) and text resolver
/// ([`resolve_slide_run_styles`]) already compute for other purposes.
///
/// **Previously in [`UNIMPLEMENTED_CLASSES`] on a stale claim.** That
/// list's own doc comment justified `FontSubstitution`'s absence by
/// saying "no fontset-fingerprint/substitution computation exists
/// anywhere in this workspace" — true of the FONT-A1 fingerprint at the
/// time (`DeterminismEnvelope::fontset_fp` was hardcoded `"unset"`; this
/// detector itself still does not touch it, that half closed separately
/// via [`crate::fonts::engine_only_fontset_fingerprint`], wired into
/// [`verify_package_cancellable`] below) but not of
/// *substitution*: `crate::fonts::family_for_typeface` has been a real,
/// wired-into-rendering substitution computation since `font-intake-003`,
/// several rounds before that claim was last written. This detector
/// closes the gap the claim should have named instead: nothing before
/// this round ever read `ResolvedRunStyle::typeface` (the run's own
/// unsubstituted requested name, preserved on that struct for exactly
/// this comparison per its own doc comment) against `ResolvedRunStyle::
/// family` (what it actually resolved to) to report a finding.
///
/// **Scope, honestly**: per-run, comparing requested typeface name to
/// resolved bundled family via [`typeface_substitution`] — see that
/// function's own doc comment for exactly what counts as "no
/// substitution" (the deck names the bundled family itself) and for the
/// one disclosed narrowing (host fonts, off by default, not reasoned
/// about here). Three of Appendix E's four `reason` enum values
/// (`"embedding_restricted"`, `"missing_glyphs"`, `"face_parse_failed"`)
/// are not emitted by this detector: this workspace has no
/// `p:embeddedFont` ingestion call site, no cmap union index, and no
/// general font-byte parse-failure detection for arbitrary candidates —
/// all three named as open gaps by `crate::fonts`'s own module doc
/// comment. Only `"not_in_fontset"` (a requested family absent from the
/// engine's own bundled set, substituted via the fontmap or the
/// catch-all fallback) is real and detected here; a run whose typeface
/// is `None` (no direct `a:latin` and no theme font-scheme slot either —
/// [`crate::text::resolve_shape_run_styles`]'s own doc comment) is
/// skipped, not flagged: there is no requested name to compare against,
/// so asserting a substitution would fabricate a finding, the same
/// abstention posture DX-REQ-15 already establishes for contrast.
///
/// A run whose owning shape has no entry in `rects` (no resolved
/// `a:xfrm`) still gets a diagnostic, with `geometry: None` — the same
/// best-effort-when-resolvable posture [`map_broken_reference`]/
/// [`map_duplicate_id`] already take, since DX-REQ-2's severity is `info`
/// regardless (unlike collision/contrast, which skip an un-rected shape
/// entirely because they need the rect to *compute* the finding itself,
/// not merely to attach one).
///
/// **FONT-REQ-6's own "LR-REQ-29 score recorded" clause is not met by
/// this detector — disclosed here, not silently.** `specs/spec16.tex:14`
/// requires "exactly one `font-substitution` diagnostic per (face,
/// fixture) with the LR-REQ-29 score recorded; absence = defect." No
/// `score` field is written into the `detail` vec below, and none
/// belongs in Appendix E's own closed field set for this class either
/// (`appendix/appE.tex:352-353`: `requested`/`used`/`reason`/
/// `metric_compatible`/`layout_affecting`/`codepoints[]`/`provenance` —
/// no `score`, and that dictionary is documented normative/closed).
/// Verified this round to be a real, two-part gap, not an oversight:
///
/// 1. **LR-REQ-29's own text disagrees with itself across specs.**
///    `specs/spec16.tex:42` defines a concrete formula: "score =
///    coverage of the run's script buckets (weight 4) + style/weight
///    distance (2) + width distance (1) + declared-vs-inferred script
///    match (1); ties by stable face id." `specs/spec04.tex:56` names
///    the *same* requirement id with different numbers and a different
///    tie-break: "weighted ranking 0.4/0.2/0.3/0.1 with FontSet-order
///    tie-break". `0.4/0.2/0.3/0.1` does not renormalize to `4/2/1/1`
///    (that vector renormalizes to `0.5/0.25/0.125/0.125`), and the two
///    orderings disagree on which axis outweighs which (spec04's third
///    slot outweighs its second; spec16's second outweighs its third) —
///    two different formulas sharing one requirement id, not a rounding
///    artifact of the same one.
/// 2. **Even choosing one formula, this workspace cannot compute its
///    largest term.** `crate::fonts`'s own module doc comment already
///    names this precisely: LR-REQ-29's scorer "needs per-face cmap/
///    script-coverage data this module has no way to compute without
///    real font parsing" — reconfirmed by grep this round: nothing
///    anywhere in this workspace builds a cmap union index, a
///    script-coverage table, or a font width-class table for any face,
///    bundled or embedded. That is the weight-4-of-8 (spec16) /
///    plurality (spec04) term of either formula. More basically still:
///    LR-REQ-29 scores a *ranked choice among fallback candidates*
///    (LR-REQ-28 step 5, "script-ranked fallback" — also named
///    not-implemented by that same module doc comment), while this
///    detector's actual substitution source, [`typeface_substitution`]/
///    [`family_for_typeface`], is a flat, single-candidate alias table
///    with no ranking step at all — so "the LR-REQ-29 score" has no
///    candidate set to rank even for the sub-terms (style/weight
///    distance, declared-vs-inferred script match) that could, in
///    principle, be computed from data this workspace already has:
///    there is no second candidate for either to be a distance *from*.
///
/// Writing a placeholder number here (a constant, or a
/// `metric_compatible`-derived proxy) would satisfy FONT-REQ-6's letter
/// while fabricating the exact value it names — precisely the "never
/// fabricate ... on adversarial input" REL-REQ-5 posture
/// [`crate::fonts::family_for_typeface`]'s own doc comment already
/// states for this same substitution pipeline, applied here to a score
/// instead of a family name. Left undone, and named here against both
/// conflicting spec passages, pending either a spec reconciliation to
/// one formula or this workspace gaining real per-face cmap/
/// script-coverage/width-class data and an actual ranked-fallback step
/// to score.
fn detect_font_substitution(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    font_scheme: &FontScheme,
    slide_number: u32,
) -> Vec<Diagnostic> {
    let rect_by_id: BTreeMap<ObjectId, ResolvedRect> = rects.iter().map(|r| (r.id, *r)).collect();
    resolve_slide_run_styles(tree, font_scheme)
        .into_iter()
        .filter_map(|style| {
            let typeface = style.typeface.as_deref()?;
            let sub = typeface_substitution(typeface)?;
            let used = family_canonical_name(sub.resolved_family);
            let geometry = rect_by_id.get(&style.shape_id).map(|r| GeometryEmu {
                x: r.off_x,
                y: r.off_y,
                cx: r.ext_cx,
                cy: r.ext_cy,
            });
            let message = if sub.metric_compatible {
                format!("{typeface} substituted with metric-compatible {used}")
            } else {
                format!("{typeface} substituted with {used} (not metric-compatible)")
            };
            let detail = vec![
                ("requested".to_string(), JsonValue::str(typeface)),
                ("used".to_string(), JsonValue::str(used)),
                ("reason".to_string(), JsonValue::str("not_in_fontset")),
                (
                    "metric_compatible".to_string(),
                    JsonValue::Bool(sub.metric_compatible),
                ),
                (
                    "layout_affecting".to_string(),
                    JsonValue::Bool(!sub.metric_compatible),
                ),
            ];
            Some(
                Diagnostic::new(
                    DiagnosticClass::FontSubstitution,
                    Severity::Info,
                    slide_number,
                    style.shape_id,
                    geometry,
                    message,
                )
                .with_detail(detail)
                .with_hint(Hint {
                    action: HintAction::EmbedFont,
                    params: vec![("family".to_string(), JsonValue::str(typeface))],
                }),
            )
        })
        .collect()
}

// ------------------------------------------- placeholder-orphan (sem-08..10)

/// Best-effort lift of a shape-bearing part by name: `None` on any failure
/// (missing part, parse error, no `p:cSld/p:spTree` spine, or the
/// internal-invariant lift error) rather than propagating -- a missing or
/// malformed layout must degrade this detector, not fail the whole slide.
///
/// A deliberate duplicate of `crate::render`'s own private function of the
/// identical name and behavior (`render.rs:287-299`), not a new algorithm:
/// the same "`render.rs` is this round's own explicitly out-of-bounds
/// file" reasoning [`find_rel_target`]'s own doc comment already gives for
/// duplicating that function applies here too -- both functions live in
/// the one module `render.rs`'s own private items cannot be promoted out
/// of without editing a file a concurrent session owns this round.
fn try_lift_named_part(
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ShapeTree> {
    let part = package.part(part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .ok()
        .flatten()
        .map(|lifted| lifted.tree)
}

/// sem-08..10 of spec06.tex's "Semantic-oracle check enumeration (the 42)"
/// battery ("orphan placeholders flagged") / Appendix E's
/// `placeholder-orphan` detail dictionary (`appendix/appE.tex:364-365`).
/// A slide placeholder (`p:ph`) whose `idx`/`type` finds no matching
/// placeholder on the slide's own layout is flagged -- LR-REQ-23's
/// idx-first/type-fallback matching rule, via
/// [`resolve_placeholder_property`] (LR-A1 step 3's own generic
/// matching/level-walk function, already real and shipped for the
/// geometry category -- see that function's own module doc comment for
/// the exact rule quoted from `specs/spec04.tex`).
///
/// **Only the layout level is queried, `master_tree` is always `None`.**
/// Appendix E's own worked example detail field is named `layout_has_match`
/// specifically -- not `master_has_match` or `chain_has_match` -- and its
/// own message ("placeholder has no matching layout placeholder; master
/// chain used") states outright that when the layout match fails, LR-A1's
/// own chain still falls through to the master for whatever properties the
/// master itself can supply; this diagnostic's job is to *name* the
/// layout-level miss, not to re-decide whether the whole slide->layout->
/// master chain resolved to nothing. Passing `master_tree: None` makes
/// [`resolve_placeholder_property`]'s own two-level walk degenerate to
/// exactly that one question -- "does `layout_tree`'s own top-level
/// placeholder set contain an LR-REQ-23 match" -- with no separate
/// re-implementation of the matching rule needed here. `extract` is the
/// trivial `|_| Some(())`: this call only ever wants the *level* (matched
/// or not), never any property value off the matched shape, so the `()`
/// marker return type deliberately carries no information beyond that
/// (the module doc comment's own "any future property category ... should
/// do the same" invitation, exercised here for a "property" that is
/// simply presence).
///
/// A placeholder that *does* match its layout produces no diagnostic at
/// all -- sem-08..10's own rule is "orphan placeholders flagged", not
/// "every placeholder's match status flagged" -- so `layout_has_match` is
/// `false` in every record this function actually emits (the field is
/// still written, matching Appendix E's own closed/required detail shape,
/// even though its value is a constant across every real record: schema
/// stability for the field wins over the local redundancy of a
/// same-answer-every-time boolean).
///
/// **Scope, matching this module's existing narrowing for placeholder
/// matching**: only top-level `p:sp`/`p:cxnSp` shapes are checked --
/// [`ShapeNode::Group`] is never walked into, mirroring
/// `xenon_layout::placeholder`'s own documented "placeholders ... never
/// nested inside a `p:grpSp`" scope note (placeholders are direct
/// `p:spTree` children per the ECMA-376 schema). `p:pic`/`p:graphicFrame`
/// placeholders also carry a `p:ph` in the lifted model
/// ([`xenon_model::tree::Picture::ph`], [`xenon_model::tree::
/// GraphicFrame::ph`]) but are not queried here: `xenon_layout::
/// placeholder`'s own matching-candidate side
/// (`placeholder_candidates`) only ever considers `ShapeNode::Shape` as a
/// *candidate* to match against, so a picture/graphicFrame-side query
/// could only ever match a `p:sp` layout placeholder anyway -- a named,
/// narrower slice of the full sem-08..10 surface, not a silent omission.
///
/// `geometry` is the placeholder's own resolved rect from `rects` when it
/// authored a direct `a:xfrm` of its own (rare for an orphan -- the common
/// case is exactly a shape *without* one, inheriting a chain that just
/// failed at the layout level), `None` otherwise -- the same
/// best-effort-when-resolvable, never-fabricated posture
/// [`map_broken_reference`]/[`map_duplicate_id`] already take for their
/// own `geometry: None` calls, except here a real rect sometimes *is*
/// available and is not thrown away when it is.
fn detect_placeholder_orphans(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    rects: &[ResolvedRect],
    slide_number: u32,
) -> Vec<Diagnostic> {
    let rect_by_id: BTreeMap<ObjectId, ResolvedRect> = rects.iter().map(|r| (r.id, *r)).collect();
    let mut out = Vec::new();
    for node in &tree.shapes {
        let (object_id, ph) = match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => match s.ph.as_ref() {
                Some(ph) => (s.id, ph),
                None => continue,
            },
            ShapeNode::Group(_) | ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => continue,
        };
        let matched =
            resolve_placeholder_property(ph, layout_tree, None, |_: &Shape| Some(())).is_some();
        if matched {
            continue;
        }
        let ph_type = ph.ph_type.clone().unwrap_or_else(|| "body".to_string());
        let idx_suffix = ph.idx.map_or_else(String::new, |idx| format!(" idx={idx}"));
        let message = format!(
            "placeholder (type {ph_type:?}{idx_suffix}) has no matching layout placeholder; \
             master chain used"
        );
        let detail = vec![
            ("ph_type".to_string(), JsonValue::str(ph_type)),
            (
                "ph_idx".to_string(),
                ph.idx
                    .map_or(JsonValue::Null, |idx| JsonValue::Int(i64::from(idx))),
            ),
            ("layout_has_match".to_string(), JsonValue::Bool(false)),
        ];
        let geometry = rect_by_id.get(&object_id).map(|r| GeometryEmu {
            x: r.off_x,
            y: r.off_y,
            cx: r.ext_cx,
            cy: r.ext_cy,
        });
        out.push(
            Diagnostic::new(
                DiagnosticClass::PlaceholderOrphan,
                Severity::Info,
                slide_number,
                object_id,
                geometry,
                message,
            )
            .with_detail(detail),
        );
    }
    out
}

// --------------------------------------------- checks filter (App L C.6.4)

/// The v0.1 diagnostic classes with **no detector implementation at all**
/// in this workspace, independent of any caller's own `checks` filter --
/// `overflow` and `autofit-mismatch`, both blocked on the identical
/// autofit/vertical-line-stacking gap this module's own top-of-file doc
/// comment names (`xenon-layout`'s `fill.rs` has no real font
/// ascent/descent/lineGap vertical-line-stacking measurement yet).
/// `overflow` needs it to know whether resolved text actually exceeds its
/// box; `autofit-mismatch` needs the same missing measurement to know
/// whether the engine's own autofit scale disagrees with what a real box
/// would require ([`DiagnosticClass::AutofitMismatch`]'s own doc comment).
/// Neither has a `xenon_verify::<name>::detect_*` module backing it the
/// way `collision`/`contrast`/`off_slide`/`reading_order`/
/// `unsupported_script` do -- checked once here, as a real fact about this
/// crate's own dependency list, rather than re-derived per call.
///
/// **`font-substitution` was here too, on a stale claim, until a previous
/// round.** The claim read "no fontset-fingerprint/substitution
/// computation exists anywhere in this workspace" -- true of the FONT-A1
/// fingerprint at the time (`DeterminismEnvelope::fontset_fp` was
/// hardcoded `"unset"`; that half was untouched by that round and closed
/// only later, by [`crate::fonts::engine_only_fontset_fingerprint`] and
/// its call site in [`verify_package_cancellable`] below) but not
/// of *substitution*: `crate::fonts::family_for_typeface` has been a real,
/// wired-into-rendering substitution computation since `font-intake-003`,
/// several rounds before this list's own doc comment was last written --
/// the two facts (fingerprint vs. substitution) were conflated. This round
/// resolves the conflation honestly by building the real detector
/// ([`detect_font_substitution`], wired below) rather than by editing the
/// stale sentence: see that function's own doc comment for the exact
/// scope it detects (`"not_in_fontset"` only, bundled-only, host fonts
/// disclosed as out of scope) and the three `reason` values it still
/// cannot emit (real gaps, not narrowed away).
///
/// `unsupported-feature` is deliberately **not** in this list even though
/// this module's own top-of-file doc comment records real, named sub-cases
/// still missing (the SPEC-15 grid, the SPEC-05 RN-REQ-1a/1b image-poster
/// case): the class itself has a real, running detector
/// ([`collect_unsupported_anim_effects`]) that does produce real
/// diagnostics for the one sub-case it does cover, so it belongs in
/// `skipped_detectors[]` only when a caller's own `checks` excludes it --
/// exactly like every other implemented class -- never unconditionally.
/// `font-substitution` now follows that identical precedent.
///
/// **`autofit-mismatch` joined this list in this round.** A previous
/// round's audit of this list's own doc comment found it (index 12 of
/// [`DiagnosticClass::COUNT`]'s 13, never constructed outside
/// `xenon-verify`'s own enum/index/test boilerplate -- confirmed again by
/// grep as of this round) but deliberately deferred adding it, because
/// doing so correctly meant updating every call site across the workspace
/// that hardcoded `skipped_detectors == vec!["overflow:not_implemented"]`
/// as a single-element vector -- real, well-scoped work for a dedicated
/// pass, not a merge-time patch. This round is that dedicated pass: every
/// such call site (`crates/xenon-cli/src/main.rs`, `crates/xenon-ffi/src/
/// abi.rs`, this file, and every `verify_*_e2e.rs`/`c_abi.rs`/
/// `engine_verify_e2e.rs` test that asserted the one-element form) now
/// expects both `"overflow:not_implemented"` and `"autofit-mismatch:
/// not_implemented"`, in that order (the array-declaration order below,
/// which is also iteration order in [`verify_package_cancellable`]'s own
/// loop over this array). With both real gaps now disclosed here, App L
/// C.6.4's "absence-of-finding vs absence-of-looking must be
/// distinguishable downstream" property is genuinely, fully satisfied for
/// every v0.1 [`DiagnosticClass`] this workspace does not yet detect --
/// not just for `overflow` as a previous round's claim narrowed it to.
/// Should a class with no detector ever be found that is *not* named
/// here, that claim would again be an aspiration rather than the current,
/// complete truth; as of this round, a workspace-wide grep found none.
const UNIMPLEMENTED_CLASSES: [DiagnosticClass; 2] =
    [DiagnosticClass::Overflow, DiagnosticClass::AutofitMismatch];

/// Whether `class` should run under `checks` -- App L C.6.4's own filter
/// semantics, and the one gate every detector call site in
/// [`verify_package_cancellable`]/[`run_geometry_detectors`] checks before
/// doing any work for its own class. `None` (the caller named no
/// `"checks"` field at all, [`parse_checks_filter`]'s own `Ok(None)`)
/// means every class this slice can produce a diagnostic for -- the
/// default behavior this method had before `checks` existed, unchanged.
/// `Some(list)` means exactly the classes `list` names, however many of
/// them this slice can actually honor: an unimplemented class named in
/// `list` still never runs (see [`UNIMPLEMENTED_CLASSES`]) -- asking for
/// it is not an error ([`parse_checks_filter`] validates only that the
/// name is a *recognized* class, not that this slice has a detector for
/// it yet), it is simply also pointless.
fn wants(checks: Option<&[DiagnosticClass]>, class: DiagnosticClass) -> bool {
    checks.map_or(true, |list| list.contains(&class))
}

/// Parse and validate App L C.6.4's `checks?:[class filter]` `opts_json`
/// field. `Ok(None)` when the field is absent (run every class this slice
/// can produce a diagnostic for). `Ok(Some(classes))` for a caller's own
/// real filter, `classes` containing only recognized [`DiagnosticClass`]
/// wire spellings ([`DiagnosticClass::as_str`]), in the caller's own order
/// (duplicates and reorderings kept -- [`wants`] only ever tests
/// membership, so nothing downstream needs `classes` deduplicated or
/// sorted).
///
/// **Rejects, rather than silently ignoring, an unrecognized class name.**
/// This is deliberately *not* API-REQ-28's "unknown JSON option fields are
/// ignored" rule: `checks` itself is a recognized field, and an
/// unrecognized *value inside* it is a different case -- the same
/// distinction [`crate::model_view::parse_diagnostics_filter`]'s own
/// `"class"` query filter already draws for the identical wire spelling
/// (an unrecognized `class` there is a typed error, not a filter that
/// silently matches nothing). App L C.6.4's own Errors line spells this
/// out for `verify` by name: `"E_INVALID_ARG (unknown check names --
/// listed)"` -- so [`crate::engine::Engine::verify`] maps this function's
/// `Err` to exactly that code, with every recognized name listed in the
/// message text.
///
/// A present-but-wrong-shaped `"checks"` (not a JSON array, or an array
/// holding a non-string element) is the same kind of caller mistake and
/// also an `Err` here, never a value silently coerced or dropped.
pub(crate) fn parse_checks_filter(opts_json: &str) -> Result<Option<Vec<DiagnosticClass>>, String> {
    let fields = object_fields(opts_json)?;
    let mut result = None;
    for (key, value) in fields {
        if key != "checks" {
            continue;
        }
        let elements = array_elements(&value)?;
        let mut classes = Vec::with_capacity(elements.len());
        for element in elements {
            let chars: Vec<char> = element.chars().collect();
            let (name, next) = parse_string(&chars, 0)
                .map_err(|_| format!("\"checks\" entries must be JSON strings, got {element:?}"))?;
            if skip_ws(&chars, next) != chars.len() {
                return Err(format!(
                    "\"checks\" entries must be JSON strings, got {element:?}"
                ));
            }
            let class = DiagnosticClass::ALL
                .into_iter()
                .find(|c| c.as_str() == name.as_str())
                .ok_or_else(|| {
                    let valid: Vec<&str> =
                        DiagnosticClass::ALL.iter().map(|c| c.as_str()).collect();
                    format!(
                        "\"checks\" names an unrecognized class {name:?}; \
                         recognized classes are {valid:?}"
                    )
                })?;
            classes.push(class);
        }
        // Last `"checks"` key wins on a duplicate, the same rule
        // `object_fields`'s own doc comment already fixes for every
        // repeated-key case in this crate.
        result = Some(classes);
    }
    Ok(result)
}

/// SPEC-06's own "Rust sketch" `verify()`: open `pptx_bytes`, resolve
/// geometry for every slide-typed part in presentation order, run every
/// detector this slice has (today: off-slide, DX-A1's sibling, plus the
/// package-wide broken-reference mapping pass -- see this module's own
/// top-of-file doc comment), and assemble one [`Report`]. Diagnostics
/// from every slide pool into a
/// single list before [`Report::set_diagnostics`] sorts it, and
/// `document.slide_count` is the real presentation-order count (the same
/// order [`crate::engine::Engine::slide_count`] and `xenon render --all`
/// already address slides by), not just "however many slides the one
/// detector happened to touch".
///
/// Only [`Package::open`]'s own fatal class maps to `Err` -- the same
/// catalog boundary [`crate::engine::Engine::open`] already uses (both
/// call the same [`map_package_error`]). Everything past that point is
/// [`verify_package`], which cannot fail: SPEC-06's API-REQ-16 posture
/// (restated by App. L C.6.4: "content problems are never errors here")
/// means a defect *found in the document* is a diagnostic, never an
/// `Err`.
///
/// This is the bytes-in entry point, for callers that hold `.pptx` bytes
/// and nothing else (`crate::verify`'s own tests, and any future CLI
/// `xenon verify`). A caller that already has an open document -- notably
/// [`crate::engine::Engine::verify`] -- calls [`verify_package_cancellable`]
/// directly instead, so the document is opened exactly once rather than
/// re-read from a retained second copy of its bytes, and so a `checks`
/// filter parsed from that caller's own `opts_json` can reach the real
/// per-class gates (this free function has no `opts_json` and always
/// runs unfiltered, via [`verify_package`]'s own `None`).
pub fn verify_document(pptx_bytes: &[u8]) -> Result<Report, XnError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits)
        .map_err(|e| map_package_error("verify", &e))?;
    Ok(verify_package(&package, &xml_limits))
}

/// The real body of SPEC-06's `verify()`, over an already-open
/// [`Package`]: resolve geometry for every slide-typed part in
/// presentation order, run every detector this slice has (today: eleven
/// of the thirteen [`DiagnosticClass`] variants have a real detector
/// wired below -- `overflow` and `autofit-mismatch` do not, and are the
/// two named by [`UNIMPLEMENTED_CLASSES`]; see that const's own doc
/// comment for why both are disclosed, blocked-on-the-same-prerequisite
/// gaps rather than oversights silently left uncorrected), and
/// assemble one [`Report`].
/// Diagnostics from every slide pool into a single list before
/// [`Report::set_diagnostics`] sorts it, and `document.slide_count` is
/// the real presentation-order count (the same order
/// [`crate::engine::Engine::slide_count`] and `xenon render --all`
/// already address slides by), not just "however many slides the one
/// detector happened to touch".
///
/// A problem confined to *one* slide (an unparseable part, or the
/// detected-impossible [`xenon_model::lift::LiftError::Internal`] class)
/// degrades that slide to a named `skipped_detectors` entry
/// (`"off_slide:slide<N>:<cause>"`) instead of failing the whole document
/// -- SPEC-06's own partial-report posture (DX-INV-5's edge-case row: a
/// detector whose input turned out unusable is *listed*, never silently
/// absent, and never allowed to blank out every other slide's real
/// findings). A slide with no `cSld/spTree` spine at all ([`lift_part`]
/// returning `Ok(None)`) is not an error: there is nothing
/// geometry-shaped on it to check.
///
/// `xml_limits` is threaded in rather than defaulted internally, matching
/// every other `xenon-core` function that re-parses package parts
/// ([`slide_order`], [`slide_size_emu`]) -- App. L C.1's own resource-limit
/// rule is that limits are engine-wide and "fixed at `open`", so the
/// caller that opened the package is the one that knows them.
///
/// A thin, infallible wrapper over [`verify_package_cancellable`] with
/// [`CancelToken::never`] and no `checks` filter (`None`: every class this
/// slice can run) -- the same `plain`/`_cancellable` split already
/// established by [`crate::render::render_all_slides`] over
/// [`crate::render::render_all_slides_cancellable`]. `checks` filtering is
/// reachable through [`crate::engine::Engine::verify`] (which parses it
/// from `opts_json` via [`parse_checks_filter`] and calls
/// [`verify_package_cancellable`] directly); this free function has no
/// `opts_json` to parse one from, so it always runs the unfiltered set,
/// matching its own pre-`checks`-filter behavior exactly.
#[must_use]
pub fn verify_package(package: &Package, xml_limits: &XmlLimits) -> Report {
    match verify_package_cancellable(package, xml_limits, &CancelToken::never(), None) {
        Ok(report) => report,
        Err(_) => unreachable!(
            "CancelToken::never() can never observe a cancel: its epoch counter is \
             allocated fresh inside `never()` and no CancelHandle to it ever escapes \
             (see CancelToken::never()'s own doc comment), so verify_package_cancellable's \
             poll point can never take its Err branch here"
        ),
    }
}

/// [`verify_package`]'s real body, with SPEC-07 API-REQ-24's cancellation
/// poll point wired into the per-slide loop below: `token.check(...)` is
/// polled once per slide-typed part, before that part's own geometry
/// resolution begins -- the same "before the unit of work starts" placement
/// [`crate::render::render_all_slides_cancellable`] already uses for its own
/// per-slide poll, and the same stage-naming convention (`<op>.<boundary>`).
///
/// `checks` is App L C.6.4's own already-parsed-and-validated class filter
/// ([`parse_checks_filter`]'s `Ok` value -- this function trusts it rather
/// than re-validating, the same "validated at the boundary, trusted past
/// it" split [`crate::model_view::parse_diagnostics_filter`] and its own
/// callers already use). `None` runs every class this slice can produce a
/// diagnostic for (this function's own pre-`checks`-filter behavior,
/// unchanged); `Some(list)` runs only the classes `list` names, gated per
/// call site through [`wants`]. Every class this call does *not* run for
/// either reason -- filtered out by `checks`, or [`UNIMPLEMENTED_CLASSES`]
/// -- is named in the returned report's own `skipped_detectors[]`, tagged
/// `"<class>:filtered"` or `"<class>:not_implemented"` respectively (App L
/// C.6.4: "a filtered-out detector [is] named" in that field; "absence-of-
/// finding vs absence-of-looking must be distinguishable downstream").
///
/// # Errors
/// The catalog's `E_CANCELLED` (code 5) when `token` observes the shared
/// cancel epoch move before or during this call; see [`CancelToken::check`]
/// for the exact comparison and the error record's `details` shape.
pub fn verify_package_cancellable(
    package: &Package,
    xml_limits: &XmlLimits,
    token: &CancelToken,
    checks: Option<&[DiagnosticClass]>,
) -> Result<Report, XnError> {
    let (slide_cx, slide_cy) =
        slide_size_emu(package, xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let names = slide_order(&package, &xml_limits).unwrap_or_else(|| slide_part_names(&package));
    let slide_of_part: BTreeMap<&str, u32> = names
        .iter()
        .enumerate()
        .map(|(idx0, name)| (name.as_str(), u32::try_from(idx0 + 1).unwrap_or(u32::MAX)))
        .collect();

    let mut diagnostics = Vec::new();
    let mut skipped_detectors = Vec::new();

    // DX-A5's "rels: dangling targets" row: every dangling internal rel
    // edge Package::open already found, package-wide, mapped into this
    // crate's own taxonomy (see map_broken_reference's own doc comment).
    if wants(checks, DiagnosticClass::BrokenReference) {
        for d in package.diagnostics() {
            if let ModelDiagnostic::BrokenReference { source, id, target } = d {
                diagnostics.push(map_broken_reference(
                    &package,
                    source,
                    id,
                    target,
                    &slide_of_part,
                ));
            }
        }
    }

    // `invalid-value`, package-open half: every structured
    // `ModelDiagnostic::InvalidValue` `Package::open` already found
    // (malformed content-types/rels rows, A14 role/type disagreements),
    // mapped package-wide the same way the `broken-reference` pass above
    // maps its own open-time diagnostics -- see `map_invalid_value`'s own
    // doc comment for the slide-attribution rule (a slide part's own
    // anomaly gets its real slide number; anything else is document-level
    // 0).
    if wants(checks, DiagnosticClass::InvalidValue) {
        for d in package.diagnostics() {
            if let ModelDiagnostic::InvalidValue {
                part,
                attr,
                raw,
                handling,
                clamped_to,
                detail,
            } = d
            {
                let slide = slide_of_part.get(part.as_str()).copied().unwrap_or(0);
                diagnostics.push(map_invalid_value(
                    part,
                    attr,
                    raw,
                    *handling,
                    clamped_to.as_deref(),
                    detail,
                    slide,
                ));
            }
        }
    }

    for (idx0, name) in names.iter().enumerate() {
        // API-REQ-24's poll point, placed before this slide's own work so a
        // cancel observed here costs nothing more (mirrors
        // `render_all_slides_cancellable`'s own placement and rationale).
        token.check("verify.slide_boundary")?;
        let slide_number = u32::try_from(idx0 + 1).unwrap_or(u32::MAX);
        let Some(part) = package.part(name) else {
            skipped_detectors.push(format!("off_slide:slide{slide_number}:part_missing"));
            continue;
        };
        let tree = match part.xml(xml_limits) {
            Ok(tree) => tree,
            Err(_) => {
                skipped_detectors.push(format!("off_slide:slide{slide_number}:xml_parse_failed"));
                continue;
            }
        };
        let mut lift_diags = Vec::new();
        let lifted = match lift_part(tree, name, &mut lift_diags) {
            Ok(Some(lifted)) => lifted,
            // No `cSld/spTree` spine: not a defect, just nothing for a
            // geometry detector to check on this part.
            Ok(None) => continue,
            Err(_) => {
                skipped_detectors.push(format!("off_slide:slide{slide_number}:lift_failed"));
                continue;
            }
        };
        // sem-11 / DX-A6's `duplicate-id`: every `Diagnostic::DuplicateId`
        // this part's own lift pass already pushed into `lift_diags`
        // (see `map_duplicate_id`'s own doc comment for the full
        // "detection upstream, reporting contract here" split), mapped
        // into this crate's own taxonomy. `dup_ordinal` reconstructs each
        // record's 1-based ordinal by counting, in the same document
        // order `lift_diags` preserves, how many times this exact
        // `cnvpr_id` has already been seen -- see `map_duplicate_id`'s own
        // doc comment for why that count provably matches `Ctx::alloc_id`'s
        // own counter.
        let mut dup_ordinal: BTreeMap<u32, u32> = BTreeMap::new();
        for d in &lift_diags {
            if let ModelDiagnostic::DuplicateId { part, cnvpr_id } = d {
                let ordinal = dup_ordinal.entry(*cnvpr_id).or_insert(0);
                *ordinal += 1;
                diagnostics.push(map_duplicate_id(part, *cnvpr_id, *ordinal, slide_number));
            }
        }
        // `invalid-value`, per-slide lift half: every structured
        // `ModelDiagnostic::InvalidValue` this part's own lift pass just
        // pushed into `lift_diags` (undecodable/unparseable attributes,
        // elements preserved unknown -- see `xenon_model::lift`'s own
        // emission sites), mapped with this slide's real number. The
        // variant's own `part` field is used rather than the loop's
        // `name` binding only for honesty of source (they are the same
        // string here by construction -- `lift_part` stamps `ctx.part`
        // from the same `name` this loop passed it).
        if wants(checks, DiagnosticClass::InvalidValue) {
            for d in &lift_diags {
                if let ModelDiagnostic::InvalidValue {
                    part,
                    attr,
                    raw,
                    handling,
                    clamped_to,
                    detail,
                } = d
                {
                    diagnostics.push(map_invalid_value(
                        part,
                        attr,
                        raw,
                        *handling,
                        clamped_to.as_deref(),
                        detail,
                        slide_number,
                    ));
                }
            }
        }
        // Three classes share this one `compile_timing` call (run at most
        // once per slide, only when at least one of them is wanted):
        //
        // - SPEC-08 AC-REQ-4/6's animEffect-filter sub-case of the
        //   `unsupported-feature` registry row: reuse `xenon_anim`'s own
        //   timing compiler (the same one `Engine::compile_timeline` calls
        //   via `compile_slide_timing`) over this slide's *already-lifted*
        //   `root_unknown`/`tree`, so this pass costs no second lift.
        //   `collect_unsupported_anim_effects` re-derives exactly the
        //   record shape this class needs from the returned tree (see that
        //   function's own doc comment).
        // - AC-REQ-11's clock-value clamps, this workspace's only source
        //   for the `invalid-value` class's timing half: the compiler's
        //   own structured `AnimDiagnostic::InvalidValue` records, mapped
        //   through `map_invalid_value` here (`name`, this slide part, is
        //   the mapped record's part identity -- a timing diagnostic is an
        //   anomaly of this slide part's own `p:timing` content).
        //   `UnparseableClockValue`/`UnresolvedPercentageClockValue` are
        //   deliberately *not* mapped: their handling is "kept raw,
        //   compiled opaque", which is none of Appendix E's closed three
        //   (`attribute_ignored_default_used`/`clamped`/`element_skipped`)
        //   -- forcing them under one of those spellings would fabricate a
        //   handling the engine did not perform.
        // - DX-A5's "timing targets (spid resolution)" sub-case of
        //   `broken-reference` (sem-31): every `BrokenTarget` the compile
        //   pushed into its own diagnostics list -- the one place an
        //   unresolvable `p:spTgt@spid` is recorded *with its spid*, which
        //   the compiled tree's own `target: None` no longer carries --
        //   mapped via `map_anim_broken_target` (see that function's own
        //   doc comment, including why the sibling `BrokenMediaReference`
        //   is deliberately not mapped alongside it). Mapped even when
        //   `compile_timing` returns `None` for the tree, harmlessly: a
        //   `BrokenTarget` can only be pushed during a successful walk, so
        //   the list is empty in every `None` case.
        //
        // The compile runs when any consuming class wants it; each
        // consumer stays gated on its own class.
        let wants_unsupported_feature = wants(checks, DiagnosticClass::UnsupportedFeature);
        let wants_invalid_value = wants(checks, DiagnosticClass::InvalidValue);
        let wants_timing_targets = wants(checks, DiagnosticClass::BrokenReference);
        if wants_unsupported_feature || wants_invalid_value || wants_timing_targets {
            let mut anim_diags = Vec::new();
            let timing_root = compile_timing(
                &lifted.root_unknown,
                name,
                &lifted.tree,
                xml_limits,
                &mut anim_diags,
            );
            if wants_unsupported_feature {
                if let Some(timing_root) = &timing_root {
                    collect_unsupported_anim_effects(timing_root, slide_number, &mut diagnostics);
                }
            }
            if wants_invalid_value {
                for d in &anim_diags {
                    if let AnimDiagnostic::InvalidValue {
                        attr,
                        raw,
                        handling,
                        clamped_to,
                        detail,
                    } = d
                    {
                        diagnostics.push(map_invalid_value(
                            name,
                            attr,
                            raw,
                            *handling,
                            clamped_to.as_deref(),
                            detail,
                            slide_number,
                        ));
                    }
                }
            }
            if wants_timing_targets {
                for d in &anim_diags {
                    if let AnimDiagnostic::BrokenTarget { spid } = d {
                        diagnostics.push(map_anim_broken_target(name, *spid, slide_number));
                    }
                }
            }
        }

        let rects = resolve_shape_rects(&lifted.tree);
        if wants(checks, DiagnosticClass::OffSlide) {
            diagnostics.extend(detect_off_slide(&rects, slide_cx, slide_cy, slide_number));
        }
        run_geometry_detectors(&lifted.tree, &rects, slide_number, checks, &mut diagnostics);

        // sem-08..10's `placeholder-orphan` (see `detect_placeholder_
        // orphans`'s own doc comment for the full rule): resolve this
        // slide's own layout part via the same rel-graph
        // `find_rel_target` walk the contrast block below uses (a
        // separate lookup, not shared with it -- `checks` may ask for
        // one class without the other), lift it best-effort via
        // `try_lift_named_part`, and run the real detector over the
        // slide's already-lifted tree and already-resolved `rects`. A
        // missing/unresolvable layout degrades `layout_tree` to `None`,
        // under which every placeholder is unconditionally orphaned (`
        // resolve_placeholder_property` with no layout tree at all always
        // returns `None`) -- an honest consequence of there being no
        // layout to match against, not a special case this call needs to
        // detect itself.
        if wants(checks, DiagnosticClass::PlaceholderOrphan) {
            let layout_name = find_rel_target(package, name, SLIDE_LAYOUT_REL_SUFFIX);
            let layout_tree =
                layout_name.and_then(|n| try_lift_named_part(package, &n, xml_limits));
            diagnostics.extend(detect_placeholder_orphans(
                &lifted.tree,
                layout_tree.as_ref(),
                &rects,
                slide_number,
            ));
        }

        // SPEC-05 RN-REQ-1a/1b / SPEC-17 MEDIA-REQ-3's own "poster
        // honesty" sub-case of the `unsupported-feature` registry row --
        // see `collect_media_poster_diagnostics`'s own doc comment for the
        // full account. Reuses `crate::image::resolve_slide_images`, the
        // exact same per-shape raw-bytes resolution `crate::render`'s own
        // production render entry points already call, so this asks the
        // identical question a real render of this slide would answer.
        if wants(checks, DiagnosticClass::UnsupportedFeature) {
            let images = resolve_slide_images(&lifted.tree, package, name);
            collect_media_poster_diagnostics(&images, &rects, slide_number, &mut diagnostics);
            // SPEC-01's own edge-case table / SPEC-17's "Charts/SmartArt"
            // row -- see `collect_graphic_frame_diagnostics`'s own doc
            // comment for the full account.
            collect_graphic_frame_diagnostics(&lifted.tree, &rects, slide_number, &mut diagnostics);
            // The sibling "recognized but malformed" table case --
            // see `collect_malformed_table_diagnostics`'s own doc comment.
            collect_malformed_table_diagnostics(
                &lifted.tree,
                &rects,
                slide_number,
                &mut diagnostics,
            );
        }

        // DX-A3's contrast/min-size detector: resolve this slide's own
        // real layout->master->theme chain (the same rel-graph walk
        // `crate::render::resolve_slide_scene_with_theme` uses, via this
        // module's own duplicated `find_rel_target` -- see that function's
        // own doc comment for why it is a duplicate, not an import), then
        // hand `detect_contrast` the real `ContrastRun`s
        // `collect_contrast_runs` assembles from resolvers this crate
        // already ships. A missing/unresolvable layout or master degrades
        // `clr_map`/`scheme` to their own empty defaults (still lets direct,
        // non-schemeClr colors resolve) and `slide_bg` to
        // `resolve_slide_background`'s own opaque-white total default --
        // graceful degrade, never a skipped slide, matching every other
        // best-effort lookup this module and `crate::theme` already take.
        if wants(checks, DiagnosticClass::Contrast) {
            let layout_name = find_rel_target(package, name, SLIDE_LAYOUT_REL_SUFFIX);
            let master_name = layout_name
                .as_deref()
                .and_then(|ln| find_rel_target(package, ln, SLIDE_MASTER_REL_SUFFIX));
            let theme_name = master_name
                .as_deref()
                .and_then(|mn| find_rel_target(package, mn, THEME_REL_SUFFIX));
            let layout_raw = layout_name
                .as_deref()
                .and_then(|n| package.part(n))
                .and_then(|p| p.xml(xml_limits).ok());
            let master_raw = master_name
                .as_deref()
                .and_then(|n| package.part(n))
                .and_then(|p| p.xml(xml_limits).ok());
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| package.part(n))
                .and_then(|p| p.xml(xml_limits).ok());

            let master_clr_map = master_raw.and_then(read_clr_map).unwrap_or_default();
            let clr_map = effective_clr_map(Some(tree), &master_clr_map);
            let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();
            let slide_bg = resolve_slide_background(
                tree, layout_raw, master_raw, theme_raw, &clr_map, &scheme,
            );

            let contrast_runs =
                collect_contrast_runs(&lifted.tree, &rects, theme_raw, &clr_map, &scheme, slide_bg);
            diagnostics.extend(detect_contrast(&contrast_runs, slide_number));
        }

        // SPEC-06's font-substitution diagnostic (DX class registry row,
        // `specs/spec06.tex:24`) -- see `detect_font_substitution`'s own
        // doc comment for the full account of what this closes and its
        // disclosed scope. Resolves only as far as this slide's own
        // theme part -- a separate rel-graph lookup from the contrast
        // block above (not shared with it: `checks` may ask for one
        // class without the other, same independent-lookup posture the
        // placeholder-orphan block above already takes for its own
        // layout lookup), stopping at `theme_raw` since `font_scheme` is
        // all this detector needs. A missing/unresolvable theme degrades
        // `font_scheme` to `FontScheme::default` (`read_font_scheme`'s
        // own doc comment) -- every run without its own direct `a:latin`
        // then inherits nothing and resolves this engine's plain Carlito
        // default, which `detect_font_substitution` correctly reports as
        // "no request to compare against", not a fabricated finding.
        if wants(checks, DiagnosticClass::FontSubstitution) {
            let layout_name = find_rel_target(package, name, SLIDE_LAYOUT_REL_SUFFIX);
            let master_name = layout_name
                .as_deref()
                .and_then(|ln| find_rel_target(package, ln, SLIDE_MASTER_REL_SUFFIX));
            let theme_name = master_name
                .as_deref()
                .and_then(|mn| find_rel_target(package, mn, THEME_REL_SUFFIX));
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| package.part(n))
                .and_then(|p| p.xml(xml_limits).ok());
            let font_scheme = theme_raw.map(read_font_scheme).unwrap_or_default();
            diagnostics.extend(detect_font_substitution(
                &lifted.tree,
                &rects,
                &font_scheme,
                slide_number,
            ));
        }
    }

    // App L C.6.4: "a filtered-out detector [is] named" in
    // `skipped_detectors[]`, and its own doc note distinguishes
    // absence-of-finding from absence-of-looking. Two distinct reasons a
    // class produced no diagnostics above, named once each here (a
    // report-wide fact, unlike the per-slide degradations pushed inside
    // the loop) rather than per slide -- `checks` is a whole-call filter,
    // not a per-slide one:
    //   - a class the caller's own `checks` excluded (only when `checks`
    //     is `Some`; `None` means every implemented class ran, so nothing
    //     to name here);
    //   - a class this slice has no detector for at all
    //     ([`UNIMPLEMENTED_CLASSES`]), independent of `checks` -- named
    //     even when `checks` never mentioned it, so a caller cannot
    //     mistake "not implemented" for "implemented, found nothing".
    // The two are mutually exclusive tags: an unimplemented class asked
    // for via `checks` is `not_implemented`, never also `filtered`.
    if let Some(list) = checks {
        for class in DiagnosticClass::ALL {
            if !UNIMPLEMENTED_CLASSES.contains(&class) && !list.contains(&class) {
                skipped_detectors.push(format!("{}:filtered", class.as_str()));
            }
        }
    }
    for class in UNIMPLEMENTED_CLASSES {
        skipped_detectors.push(format!("{}:not_implemented", class.as_str()));
    }

    let mut report = Report::new(
        env!("CARGO_PKG_VERSION").to_string(),
        DeterminismEnvelope {
            engine: env!("CARGO_PKG_VERSION").to_string(),
            // FONT-REQ-1/LR-REQ-26: "Every conformance result records the
            // FontSet fingerprint" -- the real SHA-256 fingerprint of this
            // engine's own canonical `engine-only` FontSet, not the
            // long-hardcoded "unset" placeholder this line used to carry.
            fontset_fp: engine_only_fontset_fingerprint().to_string(),
            coverage_version: "0.1".to_string(),
            tolerances_version: "unset".to_string(),
        },
        DocumentInfo {
            slide_count: u32::try_from(names.len()).unwrap_or(u32::MAX),
            kind: "pptx",
            sha256: package.input_sha256().to_string(),
        },
        Oracles {
            // `status` stays `not_run`, not `ran`: `OracleSection::ran`
            // has no partial form (no fraction field, no per-check list --
            // `ran(findings)` asserts the *whole* battery ran), and
            // flipping it here would claim all 42 of spec06.tex's
            // "Semantic-oracle check enumeration" checks executed. The
            // same "no fabricated `ran` result" discipline this
            // module's own top-of-file doc comment already states for
            // every oracle, even after seven real geometry/taxonomy
            // detectors landed with no `ran` flip. The `reason` string is
            // the honest fraction, not a fixed enum value from Appendix
            // E's own (stale, pre-widening) condensed schema.
            //
            // The fraction counts battery rows whose *named assertion*
            // has a real end-to-end reporting path, strictly scored:
            // sem-10 ("orphan placeholders flagged" --
            // `detect_placeholder_orphans`; sem-08/09's idx-uniqueness
            // and legal-enum checks are NOT wired, so the earlier round's
            // own "sem-08..10" framing is deliberately not repeated here)
            // and sem-11 ("cNvPr ids unique per part" --
            // `map_duplicate_id`). The `invalid-value` mapping pass
            // (`map_invalid_value`) is named separately, not counted: it
            // surfaces what open/lift/timing-compile already diagnose,
            // while the enumerated value checks those rows assert
            // (sem-14..30/37..42) remain unimplemented -- counting the
            // channel as checks would fabricate coverage. (This string
            // previously read "1/42 (sem-11 duplicate-id wired)": stale
            // after `placeholder-orphan` landed; corrected here in the
            // same round that wired `invalid-value` rather than left to
            // drift another round.)
            semantic: OracleSection::not_run(
                "not_implemented:2/42 (sem-10 placeholder-orphan, sem-11 duplicate-id wired; \
                 invalid-value channel live, its enumerated checks not)",
            ),
            geometry: OracleSection::not_run("not_implemented"),
            perceptual: OracleSection::not_run("raster:false"),
        },
    );
    report.skipped_detectors = skipped_detectors;
    report.set_diagnostics(diagnostics);
    Ok(report)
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

    fn corpus_pptx(name: &str) -> Vec<u8> {
        fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
    }

    /// Real end-to-end proof, single-slide fixture. **Updated this
    /// round**: this fixture's own real theme (`ppt/theme/theme1.xml`)
    /// names `Calibri` as its minor (body) latin font-scheme slot, and its
    /// one real shape's one run authors no direct `a:latin` of its own --
    /// so it genuinely inherits `Calibri`, which this engine substitutes
    /// with Carlito. Before `detect_font_substitution` existed this test
    /// asserted the report was empty (`font-substitution` was
    /// unconditionally unimplemented, so nothing could ever report this);
    /// that assertion was never actually "clean", only blind to a real
    /// finding this exact fixture always had latent in it. `checks` is
    /// unset, so every implemented class ran; `skipped_detectors[]`
    /// therefore now names the two classes this workspace still has no
    /// detector for at all (`overflow`, `autofit-mismatch` --
    /// [`UNIMPLEMENTED_CLASSES`]), in that array-declaration order.
    #[test]
    fn verify_document_real_ascii_text_fixture_reports_its_real_calibri_substitution() {
        let bytes = corpus_pptx("ascii-text.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 1);
        assert_eq!(report.summary.errors, 0);
        assert_eq!(report.summary.warnings, 0);
        assert_eq!(report.summary.infos, 1);
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.class, DiagnosticClass::FontSubstitution);
        assert_eq!(d.severity, Severity::Info);
        assert_eq!(d.slide, 1);
        assert_eq!(
            d.message,
            "Calibri substituted with metric-compatible Carlito"
        );
        let detail = d
            .detail
            .as_ref()
            .expect("font-substitution always carries detail");
        assert!(detail.contains(&("requested".to_string(), JsonValue::str("Calibri"))));
        assert!(detail.contains(&("used".to_string(), JsonValue::str("Carlito"))));
        assert!(detail.contains(&("reason".to_string(), JsonValue::str("not_in_fontset"))));
        assert!(detail.contains(&("metric_compatible".to_string(), JsonValue::Bool(true))));
        assert!(detail.contains(&("layout_affecting".to_string(), JsonValue::Bool(false))));
        let hint = d.hint.as_ref().expect("embed_font hint always attached");
        assert_eq!(hint.action, HintAction::EmbedFont);
        assert_eq!(
            hint.params,
            vec![("family".to_string(), JsonValue::str("Calibri"))]
        );
        assert_eq!(
            report.skipped_detectors,
            vec![
                "overflow:not_implemented",
                "autofit-mismatch:not_implemented"
            ]
        );
    }

    /// Locks the `font-substitution` `detail` dict to exactly Appendix
    /// E's own currently-emitted closed field set
    /// (`appendix/appE.tex:352-353`) -- guarding specifically against a
    /// `score` (or any other) field being bolted on quietly. See
    /// [`detect_font_substitution`]'s own doc comment, "FONT-REQ-6's own
    /// 'LR-REQ-29 score recorded' clause is not met by this detector",
    /// for the full, verified reason a score field does not belong here
    /// yet: `specs/spec16.tex:14`'s "LR-REQ-29 score recorded" clause
    /// names a value this workspace cannot honestly compute today (no
    /// cmap/script-coverage/width-class data, no ranked-fallback
    /// candidate set, and `specs/spec04.tex:56` disagrees with
    /// `specs/spec16.tex:42` on what the formula even is). This test
    /// exists so that "fix" is never a silent one-line addition of a
    /// fabricated number: touching this assertion is the forcing
    /// function that makes a future author read that doc comment first.
    #[test]
    fn font_substitution_detail_has_no_lr_req_29_score_field_yet() {
        let bytes = corpus_pptx("ascii-text.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.class, DiagnosticClass::FontSubstitution);
        let detail = d
            .detail
            .as_ref()
            .expect("font-substitution always carries detail");
        let mut keys: Vec<&str> = detail.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "layout_affecting",
                "metric_compatible",
                "reason",
                "requested",
                "used",
            ],
            "font-substitution detail field set changed -- if a `score` field \
             was just added, first read `detect_font_substitution`'s own doc \
             comment on why LR-REQ-29's score has never been safe to fabricate"
        );
    }

    /// Real end-to-end proof, the shapeless multi-slide fixture: proves
    /// `verify_document` actually iterates every presentation-order slide
    /// (not just the first), reporting the real `document.slide_count`
    /// even when every slide is empty. This fixture's own theme also
    /// names `Calibri` (same as the single-slide fixture above), but
    /// every slide's `p:spTree` is genuinely empty (no shapes, no runs)
    /// -- so, unlike that fixture, there is truly nothing here for
    /// `detect_font_substitution` (or any other detector) to find, and
    /// the report stays clean for a real reason, not an unimplemented
    /// one. `skipped_detectors[]` names the two classes this workspace
    /// has no detector for at all ([`UNIMPLEMENTED_CLASSES`]), regardless
    /// of how many slides were walked.
    #[test]
    fn verify_document_real_three_slide_fixture_reports_three_slides_and_stays_clean() {
        let bytes = corpus_pptx("three-slides.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 3);
        assert!(report.diagnostics.is_empty());
        assert_eq!(
            report.skipped_detectors,
            vec![
                "overflow:not_implemented",
                "autofit-mismatch:not_implemented"
            ]
        );
    }

    /// `Package::open`'s own fatal class (garbage, non-ZIP bytes) must
    /// surface as a mapped `XnError`, the same catalog boundary
    /// `Engine::open` uses -- not a panic, not a silently empty report.
    #[test]
    fn verify_document_maps_garbage_bytes_to_a_catalog_error() {
        let bytes = b"this is not a zip file at all, just text".to_vec();
        let err = verify_document(&bytes).expect_err("garbage bytes must not verify");
        assert_eq!(err.name(), "E_NOT_OPC");
    }

    /// Two real `p:sp` shapes, same schema as `corpus/00_smoke/ascii-
    /// text.pptx`'s own authored `slide1.xml` -- one plain-Latin run, one
    /// run mixing an unsupported Mongolian-script word between two Latin
    /// words. Parsed and lifted directly (`RawTree::parse` + `lift_part`),
    /// bypassing the OPC/zip container this module's own detector wiring
    /// never touches, so these two tests exercise exactly
    /// `collect_shape_facts`/`run_geometry_detectors` -- the real
    /// `unsupported-script` wiring this round adds -- and nothing else.
    const UNSUPPORTED_SCRIPT_SLIDE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Latin box"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="914400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Hello world</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="Mongolian box"/>
          <p:cNvSpPr txBox="1"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="3200400"/>
            <a:ext cx="6096000" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:noFill/>
        </p:spPr>
        <p:txBody>
          <a:bodyPr wrap="square"/>
          <a:lstStyle/>
          <a:p><a:r><a:rPr lang="en-US"/><a:t>Hello ᠮᠣᠩᠭᠣᠯ world</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

    fn lift_literal_slide(xml: &str) -> ShapeTree {
        let xml_limits = XmlLimits::default();
        let tree = xenon_xml::rawtree::RawTree::parse(xml.as_bytes(), &xml_limits)
            .expect("fixture XML is well-formed");
        let mut diags = Vec::new();
        lift_part(&tree, "/ppt/slides/slide1.xml", &mut diags)
            .expect("lift is infallible for this fixture")
            .expect("fixture has a cSld/spTree spine")
            .tree
    }

    /// `collect_shape_facts` (this round's own extension) must record each
    /// text-bearing shape's own real concatenated run text, and leave a
    /// non-text-bearing shape's `text` empty -- the one new fact
    /// `unsupported-script` needs that no earlier detector's facts
    /// carried.
    #[test]
    fn collect_shape_facts_records_each_shapes_own_real_text() {
        let tree = lift_literal_slide(UNSUPPORTED_SCRIPT_SLIDE_XML);
        let facts = collect_shape_facts(&tree);
        assert_eq!(facts.len(), 2, "both real shapes must get a facts entry");
        let texts: std::collections::BTreeSet<String> =
            facts.values().map(|f| f.text.clone()).collect();
        assert!(
            texts.contains("Hello world"),
            "the Latin shape's own exact text must be recorded: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("ᠮᠣᠩᠭᠣᠯ")),
            "the Mongolian shape's own real run text must be recorded verbatim: {texts:?}"
        );
    }

    /// The real wiring, end to end at the private-function level: a real
    /// lifted tree's real resolved rects, run through the actual
    /// production `run_geometry_detectors` (not a test-side
    /// reimplementation of the join), must flag exactly the shape whose
    /// own real text carries the unsupported Mongolian run -- and never
    /// the pure-Latin shape next to it.
    #[test]
    fn run_geometry_detectors_flags_only_the_shape_with_the_real_unsupported_script_run() {
        let tree = lift_literal_slide(UNSUPPORTED_SCRIPT_SLIDE_XML);
        let rects = resolve_shape_rects(&tree);
        assert_eq!(rects.len(), 2);

        let mut diagnostics = Vec::new();
        run_geometry_detectors(&tree, &rects, 1, None, &mut diagnostics);

        let unsupported: Vec<&Diagnostic> = diagnostics
            .iter()
            .filter(|d| d.class == DiagnosticClass::UnsupportedScript)
            .collect();
        assert_eq!(
            unsupported.len(),
            1,
            "exactly one unsupported-script finding out of the real wiring, got {diagnostics:?}"
        );
        let finding = unsupported[0];
        assert_eq!(finding.slide, 1);
        let mongolian_rect = rects
            .iter()
            .find(|r| r.off_y == 3_200_400)
            .expect("the Mongolian shape's own real resolved rect");
        assert_eq!(
            finding.object_id, mongolian_rect.id,
            "the finding must target the real Mongolian shape's own ObjectId, not the Latin one"
        );
    }

    /// [`cap_raw_256`]'s own contract (Appendix E: "`raw` (required;
    /// capped 256 bytes, escaped)"): strings at or under the cap pass
    /// through unchanged.
    #[test]
    fn cap_raw_256_passes_short_strings_through_unchanged() {
        assert_eq!(cap_raw_256("short"), "short");
        assert_eq!(cap_raw_256(""), "");
        let exactly_256 = "x".repeat(256);
        assert_eq!(cap_raw_256(&exactly_256), exactly_256);
    }

    /// A long all-ASCII string (one byte per char, so no char-boundary
    /// back-off is ever needed) truncates to exactly 256 bytes.
    #[test]
    fn cap_raw_256_truncates_a_long_ascii_string_to_exactly_256_bytes() {
        let long = "y".repeat(300);
        let capped = cap_raw_256(&long);
        assert_eq!(capped.len(), 256);
        assert_eq!(capped, "y".repeat(256));
    }

    /// The char-boundary back-off this function's own doc comment
    /// describes, exercised for real: 90 repeats of the 3-byte U+20AC
    /// (EURO SIGN) is 270 bytes, and byte offset 256 falls mid-scalar
    /// (256 is not a multiple of 3) -- the cap must back off to the
    /// nearest real boundary (255, 85 whole scalars) rather than panic
    /// in the slice or emit a truncated/invalid UTF-8 tail.
    #[test]
    fn cap_raw_256_backs_off_to_a_char_boundary_never_splitting_a_multibyte_scalar() {
        let long: String = std::iter::repeat('\u{20AC}').take(90).collect();
        assert_eq!(long.len(), 270, "90 * 3-byte scalars");
        let capped = cap_raw_256(&long);
        assert!(
            capped.len() <= 256,
            "must never exceed the cap: {}",
            capped.len()
        );
        assert!(
            long.is_char_boundary(capped.len()),
            "must land on a real char boundary, not mid-scalar"
        );
        assert!(
            capped.chars().all(|c| c == '\u{20AC}'),
            "every char in the capped output must still be a whole, valid scalar: {capped:?}"
        );
        assert_eq!(
            capped.len(),
            255,
            "85 whole 3-byte scalars fit at or under 256 bytes; the 86th does not"
        );
    }
}
