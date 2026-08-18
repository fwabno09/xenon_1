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
//! **What is still honestly missing** (this run's own scope line, not a
//! silent gap): 3 of the 9 v0.1 detector classes (`off-slide`,
//! `broken-reference`, `collision`, `reading-order`, `unsupported-script`,
//! and now `unsupported-feature` (animEffect-filter sub-case only) are
//! the six landed so far; `overflow` in
//! particular is *blocked*, not merely
//! unstarted -- its registry rule thresholds a "recorded overflow extent
//! ... after autofit" that no part of this workspace computes, since
//! `xenon-layout`'s own crate doc comment lists autofit and vertical line
//! stacking among its unimplemented pieces); DX-A2's picture-*header*
//! opacity sniffing, so every `p:pic` and every fill this pass cannot
//! resolve classifies as the registry's own `unknown` and lands at `info`
//! severity; the placeholder-role tier of DX-REQ-10's reading-order
//! derivation; only *dangling internal rel
//! edges* are mapped for `broken-reference` -- DX-A5's other named
//! sub-checks (timing/`spid` targets, notes-slide links specifically, the
//! `anim_target_missing`/`external_never_fetched` detail modes) are not;
//! the `unsupported-feature` SPEC-15 grid and SPEC-05 RN-REQ-1a/1b
//! sub-cases named above; every oracle (`semantic`/`geometry`/
//! `perceptual` all report
//! `not_run: not_implemented` -- never a fabricated `ran` result);
//! `fontset_fp` (still hardcoded `"unset"` -- no fontset-fingerprint
//! computation exists anywhere in this workspace yet); the input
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

use xenon_anim::node::{compile_timing, EffectClassification, TimingNode};
use xenon_layout::geometry::{resolve_shape_rects, ResolvedRect};
use xenon_model::diag::Diagnostic as ModelDiagnostic;
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_model::tree::{Shape, ShapeNode, ShapeTree};
use xenon_opc::container::OpcLimits;
use xenon_verify::collision::{detect_collision, CollisionShape, Opacity};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Hint, HintAction, ObjectId, Severity};
use xenon_verify::json::JsonValue;
use xenon_verify::off_slide::detect_off_slide;
use xenon_verify::reading_order::{detect_reading_order, ReadingOrderShape};
use xenon_verify::report::{DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report};
use xenon_verify::unsupported_script::{detect_unsupported_script, TextShape};
use xenon_xml::guard::XmlLimits;

use crate::cancel::CancelToken;
use crate::error::{map_package_error, XnError};
use crate::presentation::{slide_order, slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};
use crate::render::slide_part_names;
use crate::theme::element_local_name;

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
/// rather than guessed, matching this slice's own documented scope line
/// (timing targets are not part of what this pass detects yet).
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
/// diagnostic for that, which this pass does not duplicate) is skipped
/// outright: DX-INV-2 requires every diagnostic be addressable by a
/// real [`ObjectId`], and there is no real one to fabricate here.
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
fn run_geometry_detectors(
    tree: &ShapeTree,
    rects: &[ResolvedRect],
    slide_number: u32,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let facts = collect_shape_facts(tree);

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
/// [`crate::engine::Engine::verify`] -- calls [`verify_package`] directly
/// instead, so the document is opened exactly once rather than re-read
/// from a retained second copy of its bytes.
pub fn verify_document(pptx_bytes: &[u8]) -> Result<Report, XnError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits)
        .map_err(|e| map_package_error("verify", &e))?;
    Ok(verify_package(&package, &xml_limits))
}

/// The real body of SPEC-06's `verify()`, over an already-open
/// [`Package`]: resolve geometry for every slide-typed part in
/// presentation order, run every detector this slice has (today:
/// off-slide alone -- DX-A1's sibling), and assemble one [`Report`].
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
/// [`CancelToken::never`] -- the same `plain`/`_cancellable` split already
/// established by [`crate::render::render_all_slides`] over
/// [`crate::render::render_all_slides_cancellable`].
#[must_use]
pub fn verify_package(package: &Package, xml_limits: &XmlLimits) -> Report {
    match verify_package_cancellable(package, xml_limits, &CancelToken::never()) {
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
/// # Errors
/// The catalog's `E_CANCELLED` (code 5) when `token` observes the shared
/// cancel epoch move before or during this call; see [`CancelToken::check`]
/// for the exact comparison and the error record's `details` shape.
pub fn verify_package_cancellable(
    package: &Package,
    xml_limits: &XmlLimits,
    token: &CancelToken,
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
        // SPEC-08 AC-REQ-4/6's animEffect-filter sub-case of the
        // `unsupported-feature` registry row: reuse `xenon_anim`'s own
        // timing compiler (the same one `Engine::compile_timeline` calls
        // via `compile_slide_timing`) over this slide's *already-lifted*
        // `root_unknown`/`tree`, so this pass costs no second lift. Its
        // own diagnostics list is intentionally not merged into this
        // report -- `collect_unsupported_anim_effects` re-derives exactly
        // the record shape this class needs from the returned tree
        // instead (see that function's own doc comment).
        let mut anim_diags = Vec::new();
        if let Some(timing_root) = compile_timing(
            &lifted.root_unknown,
            name,
            &lifted.tree,
            xml_limits,
            &mut anim_diags,
        ) {
            collect_unsupported_anim_effects(&timing_root, slide_number, &mut diagnostics);
        }

        let rects = resolve_shape_rects(&lifted.tree);
        diagnostics.extend(detect_off_slide(&rects, slide_cx, slide_cy, slide_number));
        run_geometry_detectors(&lifted.tree, &rects, slide_number, &mut diagnostics);
    }

    let mut report = Report::new(
        env!("CARGO_PKG_VERSION").to_string(),
        DeterminismEnvelope {
            engine: env!("CARGO_PKG_VERSION").to_string(),
            fontset_fp: "unset".to_string(),
            coverage_version: "0.1".to_string(),
            tolerances_version: "unset".to_string(),
        },
        DocumentInfo {
            slide_count: u32::try_from(names.len()).unwrap_or(u32::MAX),
            kind: "pptx",
            sha256: package.input_sha256().to_string(),
        },
        Oracles {
            semantic: OracleSection::not_run("not_implemented"),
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

    /// Real end-to-end proof, single-slide fixture: the one real,
    /// on-slide shape produces zero diagnostics and the envelope reports
    /// the correct real slide count.
    #[test]
    fn verify_document_real_ascii_text_fixture_is_clean() {
        let bytes = corpus_pptx("ascii-text.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 1);
        assert!(report.diagnostics.is_empty());
        assert_eq!(report.summary.errors, 0);
        assert!(report.skipped_detectors.is_empty());
    }

    /// Real end-to-end proof, the shapeless multi-slide fixture: proves
    /// `verify_document` actually iterates every presentation-order slide
    /// (not just the first), reporting the real `document.slide_count`
    /// even when every slide is empty.
    #[test]
    fn verify_document_real_three_slide_fixture_reports_three_slides_and_stays_clean() {
        let bytes = corpus_pptx("three-slides.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 3);
        assert!(report.diagnostics.is_empty());
        assert!(report.skipped_detectors.is_empty());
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
        run_geometry_detectors(&tree, &rects, 1, &mut diagnostics);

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
}
