//! xenon-anim: SPEC-08 Timeline IR compiler.
//!
//! **This is a first slice, not the animation compiler in full — read
//! this before assuming any capability below.** Read the owning spec
//! (`specs/spec08.tex`) + its Appendix K B.12 recipe before extending this
//! crate.
//!
//! ## Architecture: "pure model consumer" (ARCH-REQ-1)
//! `spec02.tex`'s own crate-by-crate reference names this crate
//! `xenon-anim: Timing lift + IR compiler + deterministic ids. Pure model
//! consumer.` — and `layer_check.rs` (SPEC-02's own ARCH-REQ-6 layering
//! lint, `crates/xenon-core/tests/layer_check.rs`) mechanically enforces
//! `xenon-anim -> xenon-model` as the *only* internal edge this crate may
//! declare, in `[dependencies]` **or** any `tests/`' `[dev-dependencies]`.
//! `p:timing` is not lifted into `xenon-model`'s own typed tree at all
//! yet (SPEC-01 B.5 capture keeps it, byte-verbatim, in
//! `LiftedPart::root_unknown` — AC-INV-1's own sidecar/raw-preservation
//! guarantee applies regardless of whether this crate exists), so reaching
//! *into* that raw byte span at all needs the same SEC-REQ-2-hardened
//! parser the rest of the engine already runs every part through
//! (spec08.tex's own "no new parsing surface beyond the already-hardened
//! XML layer" directive) — `xenon-model/src/tree.rs` re-exports
//! `RawTree`/`XmlError`/`XmlLimits`/`RawKind`/`attr_value` for exactly
//! this reason (see that re-export block's own doc comment), the same
//! concession that module's pre-existing `UnknownBag` re-export already
//! made for `xenon-layout`.
//!
//! ## What this slice does
//!
//! - **Locates** the `p:timing` element inside a `LiftedPart::root_unknown` bag and re-parses it through the hardened front door ([`raw::find_element_bytes`]).
//! - **Walks** the resulting tree's structural containers (`p:par`/`p:seq`, with `p:excl` folded into `par` plus a diagnostic per the v1.9 node-mapping table) and generic behavior leaves (`p:set`/`p:anim`/`p:animEffect`/`p:animMotion`/`p:animRot`/`p:animScale`/`p:cmd`/`p:audio`/`p:video`), recursively, in document order ([`node::compile_timing`]).
//! - **Resolves targets**: `p:spTgt@spid` maps to `ObjectId`, through the exact B.4 `cNvPr` identity formula (`xenon_model::object_id::ObjectId::derive_shape`), walked recursively through group shapes; an unresolvable spid keeps its owning node with `target: None` and a [`diag::Diagnostic::BrokenTarget`] (AC-REQ-2) ([`target::resolve_spid`]). A `p:tgtEl` naming a kind other than `p:spTgt` (`p:inkTgt`, `p:sldTgt`, any other kind this slice doesn't model) also resolves `target: None`, but with a distinct [`diag::Diagnostic::UnsupportedFeature`] pushed instead, per the v1.9 node-mapping table's own `p:tgtEl/inkTgt` etc. row ([`target::tgtel_child_kind`]) — for **both** places `p:tgtEl` appears: a behavior's own target (`node.rs`'s own private `compile_behavior`) and the `p:cond`/`onClick` trigger row (`trigger.rs`'s own private `click_target_trigger`) now push the identical diagnostic shape/wording, closing what was briefly a sibling gap between the two (see [`trigger::Trigger::ClickTarget`]'s own doc comment for the trigger-row side).
//! - **Normalizes time to milliseconds** (AC-REQ-11): `p:cTn@dur` and `p:cond@delay` recognize `"indefinite"`; negative values clamp to zero plus a diagnostic; values beyond 24h (86,400,000 ms) clamp plus a diagnostic; unparseable values are kept raw plus a diagnostic; `p:cTn@repeatCount`'s own distinct thousandths-of-a-repeat unit is parsed too ([`time`]). **AC-REQ-11's third clause** (percentage-of-parent-time resolution) is closed for both `p:cTn@dur` and `p:cond@delay` now: [`node::compile_node`]'s recursive walk threads each node's immediate parent's own already-resolved duration down to it, and [`time::parse_clock_value_ms_with_parent`] resolves a `"N%"` value against that parent duration when it is concretely defined (a real `dur`, resolved to a millisecond count — not absent/`"indefinite"`/raw), else compiles it opaque (`ClockValue::Raw` plus `Diagnostic::UnresolvedPercentageClockValue`), per the spec text's own "where defined ... else compile opaque." [`trigger::parse_cond`]'s own call sites ([`node::compile_common_time_node`]'s `start_triggers`, [`node::nav_conds`]'s `prevCondLst`/`nextCondLst`) now thread the same parent-duration value their own sibling `dur` resolution already uses — see [`trigger::parse_cond`]'s own doc comment for exactly which value each call site passes.
//! - **Normalizes trigger edges** per the spec's own "Trigger & condition mapping (expanded)" table: `delay="N"` becomes `Auto`; `delay="indefinite"` with no `evt` becomes `Click`; `evt="onPrev"`/`"onNext"` become `NavPrev`/`NavNext`; `evt="onClick"` plus `spTgt` becomes `ClickTarget` (target resolution included); `evt="onBegin"`/`"onEnd"` plus `p:tn@val` becomes the raw referenced `p:cTn@id` (not yet an IR node id — see below) ([`trigger`]).
//! - **Reads multi-condition OR-lists in full**: `p:stCondLst`/`p:prevCondLst`/`p:nextCondLst`/`p:endCondLst` each keep *every* `p:cond` child, in document order (not just the first) — [`node::CommonTimeNode::start_triggers`]/[`node::CommonTimeNode::end_triggers`]/[`node::TimingContainer::nav_triggers`] are `Vec<Trigger>`, since OOXML's own semantics for these lists is "fires on the first satisfied condition among however many are listed." [`flatten::flatten`]'s own compile-time span assignment reflects this too: a `p:stCondLst` condition this crate can *prove* dead (a `Trigger::ClickTarget` whose own `spTgt` never resolved — AC-REQ-2) does not get to shadow a later, real, satisfiable condition in the same list (see [`node::CommonTimeNode::effective_start_trigger`]'s own doc comment).
//! - **Records end conditions**: spec08.tex's own "Trigger & condition mapping (expanded)" table, row 7 ("repeat + end conditions | `{repeat_x1000, end:trigger?}` | `endSync` recorded verbatim (consumer semantics)") — a `p:cTn`'s own `p:endCondLst/p:cond` children are normalized into [`node::CommonTimeNode::end_triggers`] (same OR-list machinery/semantics as `start_triggers`, above), and `p:cTn@endSync` is captured verbatim into [`node::CommonTimeNode::end_sync`], raw/unmapped — the table's own "recorded verbatim" directive taken at face value, same raw-field posture already taken for `fill`/`node_type` (no new enum/classification).
//! - **Assigns deterministic node ids and flattens relative times to absolute ones** (AC-REQ-10 + the v1.7/v1.9 `assign(node, t0)` pass): a monotonic `"n"`-plus-ordinal pre-order counter, and each node's own absolute start in ms (`None` when a click/nav/node-reference gate or an indefinite duration makes that genuinely unknowable at compile time) — see [`flatten`]'s own top doc comment for the full three-way AC-REQ-10 spec self-contradiction and the exact reasoning behind the reading this crate picked, plus every other documented policy call the spec's own restated formula leaves open (what `child.delay` means for each `Trigger` kind, the deliberately asymmetric `Par`-skips/`Seq`-propagates null handling, and a residual gap this slice found and disclosed rather than silently patched: `Seq` children's own click gates aren't consulted by the literal formula at all).
//! - **Classifies `p:animEffect` typed-vs-opaque against `effects_set_v0`** (round 3's own slice — closed for `p:animEffect` specifically, the one element the v1.9 node-mapping table names as the effect-class source; other behavior kinds (`p:anim`/`p:animMotion`/`p:animRot`/`p:animScale`) remain deferred; `transitions_set_v0` is closed separately, see the next bullet): [`node::EffectFilter`] is a five-name set (`fade`/`slide`/`wipe`/`blinds`/`barn`) grounded in every `filter` value actually observed across this repo's entire available real-world corpus (spec08.tex's own text names the "final typed set" an open question, never resolved anywhere in the spec — see [`node::EffectFilter`]'s own doc comment for the full corpus-scan evidence and why this is a deliberate v0, not completeness); [`node::EffectClass`] (`entrance`/`emphasis`/`exit`) is derived from `p:animEffect@transition`; a filter outside the five-name set (or absent) compiles [`node::EffectClassification::Opaque`] plus a [`diag::Diagnostic::UnsupportedFeature`], per spec08.tex's own worked "spiral" exotic-effect example (AC-TC-2).
//! - **Classifies `p:transition` typed-vs-opaque against `transitions_set_v0`** (this round's own slice — closes the `p:transition` half of what used to be a flat "`p:transition` and `p:bldLst` … neither is read/diagnosed yet" bullet below; `p:bldLst` remains untouched, see below): [`transition::compile_transition`] locates the one `p:transition` element for a slide (the identical `root_unknown`/[`raw::find_element_bytes`] lookup [`node::compile_timing`] already performs for `p:timing`, `p:transition` being that element's own sibling under `p:sld`'s root) and classifies its own visual-effect child element against the closed six-value `Transition.kind` enum (`none`/`cut`/`fade`/`push`/`wipe`/`split`, appE.tex's own JSON Schema) — everything else compiles [`transition::TransitionClassification::Opaque`] plus a [`diag::Diagnostic::UnsupportedFeature`], the identical `Typed`/`Opaque` shape [`node::EffectClassification`] already established for `p:animEffect`, though `Transition`'s own IR schema has no `Node(kind=opaque)`-style sibling shape to receive it — see [`transition::TransitionClassification`]'s own doc comment for how `xenon_core::timeline` encodes it (`"kind":"cut"` + `approx:"opaque_as_cut"` + `reason`). Also reads `advClick`/`advTm` into [`transition::Advance`] and the per-slide `p14:dur` extension attribute (real PowerPoint's own numeric-duration escape hatch — Appendix E's own base schema has no numeric duration attribute at all) into [`transition::TransitionInfo::duration_ms`], both through this crate's existing local-name-only attribute matching. PowerPoint's own `mc:AlternateContent` form (its only form for a custom duration, `p14:dur` in the `mc:Choice`) is read too: the Fallback, unless a Choice says the same thing plus a duration — see that module's "PowerPoint's wrapped form" section. A slide with no `p:transition` element at all, plain or wrapped, compiles to `None` (AC-REQ-6's own edge case: "Transition on only some slides -> per-slide transition present/absent accordingly").
//!
//! Proven end-to-end (not just unit-tested) on a real found file:
//! `Test_Examples/pptx/poi_keyframes.pptx` (28 real `<p:timing>` slides,
//! `Test_Examples/README.md`'s own entry) — see
//! `crates/xenon-core/tests/anim_e2e.rs`. The [`flatten`] module added in
//! round 2 is proven only against hand-authored fixtures compiled through
//! the real parser (same style as `node.rs`'s/`time.rs`'s/`trigger.rs`'s
//! own unit tests) — `Test_Examples/` is an ad hoc, untracked, local-only
//! corpus not present in every environment (including the one round 2
//! was built in), so no claim is made here that [`flatten`] has been
//! exercised against that real file's own click-gated `mainSeq` shape.
//!
//! ## What this slice deliberately does NOT do (say plainly, not silently)
//!
//! - **Typed-vs-opaque effect classification beyond `p:animEffect`/`p:transition`.** `p:anim@attrName`, `p:animMotion`/`p:animRot`/`p:animScale`'s own attribute/path semantics remain raw/absent. [`node::BehaviorNode::element`] still carries only the raw tag name for every non-`animEffect` behavior kind. (`transitions_set_v0` — `p:transition` — is now closed; see the "Classifies `p:transition`" bullet above.)
//! - **IR JSON serialization and `ir_version`.** Nothing in this crate produces the Appendix E §3 JSON shape yet — [`node::TimingNode`] is an internal Rust tree, not a serializable IR object.
//! - **Collects `media_deps`**: [`media::collect_media_deps`] walks the compiled timing tree, resolves each `p:audio`/`p:video` behavior's own referenced media part name (reaching into its target shape's own raw, untyped `p:nvPicPr` bytes for `a:videoFile`/`a:audioFile@r:link`, then through a caller-supplied slice of the owning part's own `xenon_model::rels::RelEdge`s), and returns the AC-REQ-10-sorted, deduplicated `media_deps` list plus `requires_media_runtime` — see that module's own top doc comment for the full "what counts as broken, and what name survives for it" account (AC-REQ-9's "media_deps still lists the name" edge case, both of its distinguishable broken shapes).
//! - **`p:bldLst`** — not read/diagnosed yet (`p:transition`, formerly listed alongside it in this same bullet, is now closed — see the "Classifies `p:transition`" bullet above; `p:tgtEl` non-`spTgt` target kinds, formerly listed alongside these for *both* the behavior-target and `onClick`-trigger-row cases, are now closed for both — see the "Resolves targets" bullet above; multi-condition OR-lists, also formerly listed alongside these, are now read in full — see the "Reads multi-condition OR-lists in full" bullet above; `media_deps` collection, also formerly listed here, is now closed — see the "Collects `media_deps`" bullet above), plus full dangling-`p:tn`-reference cross-checking against real authored `p:cTn@id`s elsewhere in the tree (only the structurally-absent case is diagnosed — see [`diag::Diagnostic::DanglingNodeReference`]).
//! - **The SEC-REQ-7 256-deep-nesting edge case's own "that one subtree opaque, the rest still compiles" granularity** — a guard rejection or well-formedness failure on the extracted `<p:timing>` bytes collapses to one whole-tree [`diag::Diagnostic::InvalidStructure`] in this slice (see [`node::compile_timing_bytes`]'s own doc comment).
//! - **The `xenon timeline` CLI verb.** Not wired — there is no IR JSON to output yet (the point above), so a CLI command would have nothing meaningful to print.
#![forbid(unsafe_code)]

pub mod diag;
pub mod flatten;
pub mod media;
pub mod node;
pub mod raw;
pub mod target;
pub mod time;
pub mod transition;
pub mod trigger;

#[cfg(test)]
mod test_support;
