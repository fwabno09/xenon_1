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
//! - **Resolves targets**: `p:spTgt@spid` maps to `ObjectId`, through the exact B.4 `cNvPr` identity formula (`xenon_model::object_id::ObjectId::derive_shape`), walked recursively through group shapes; an unresolvable spid keeps its owning node with `target: None` and a [`diag::Diagnostic::BrokenTarget`] (AC-REQ-2) ([`target::resolve_spid`]).
//! - **Normalizes time to milliseconds** (AC-REQ-11): `p:cTn@dur` and `p:cond@delay` recognize `"indefinite"`; negative values clamp to zero plus a diagnostic; values beyond 24h (86,400,000 ms) clamp plus a diagnostic; unparseable values are kept raw plus a diagnostic; `p:cTn@repeatCount`'s own distinct thousandths-of-a-repeat unit is parsed too ([`time`]).
//! - **Normalizes trigger edges** per the spec's own "Trigger & condition mapping (expanded)" table: `delay="N"` becomes `Auto`; `delay="indefinite"` with no `evt` becomes `Click`; `evt="onPrev"`/`"onNext"` become `NavPrev`/`NavNext`; `evt="onClick"` plus `spTgt` becomes `ClickTarget` (target resolution included); `evt="onBegin"`/`"onEnd"` plus `p:tn@val` becomes the raw referenced `p:cTn@id` (not yet an IR node id — see below) ([`trigger`]).
//! - **Assigns deterministic node ids and flattens relative times to absolute ones** (AC-REQ-10 + the v1.7/v1.9 `assign(node, t0)` pass): a monotonic `"n"`-plus-ordinal pre-order counter, and each node's own absolute start in ms (`None` when a click/nav/node-reference gate or an indefinite duration makes that genuinely unknowable at compile time) — see [`flatten`]'s own top doc comment for the full three-way AC-REQ-10 spec self-contradiction and the exact reasoning behind the reading this crate picked, plus every other documented policy call the spec's own restated formula leaves open (what `child.delay` means for each `Trigger` kind, the deliberately asymmetric `Par`-skips/`Seq`-propagates null handling, and a residual gap this slice found and disclosed rather than silently patched: `Seq` children's own click gates aren't consulted by the literal formula at all).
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
//! - **Typed-vs-opaque effect classification** against `effects_set_v0`/`transitions_set_v0`. `p:animEffect@filter`, `p:anim@attrName`, and similar attributes are not parsed into typed fields at all; [`node::BehaviorNode::element`] carries only the behavior's own raw tag name. (Still open after round 2 — round 2 spent its one slice on AC-REQ-10 + the flattening pass instead; see [`flatten`]'s own top doc comment.)
//! - **IR JSON serialization and `ir_version`.** Nothing in this crate produces the Appendix E §3 JSON shape yet — [`node::TimingNode`] is an internal Rust tree, not a serializable IR object.
//! - **`p:transition`, `p:bldLst`, `media_deps` collection, percentage-of-parent time resolution, `p:tgtEl`/`inkTgt` non-`spTgt` target kinds, and multi-condition OR-lists** (only the first `p:cond` per `stCondLst`/`prevCondLst`/`nextCondLst` is read — see [`node::CommonTimeNode::start_trigger`]'s own doc comment), plus full dangling-`p:tn`-reference cross-checking against real authored `p:cTn@id`s elsewhere in the tree (only the structurally-absent case is diagnosed — see [`diag::Diagnostic::DanglingNodeReference`]).
//! - **The SEC-REQ-7 256-deep-nesting edge case's own "that one subtree opaque, the rest still compiles" granularity** — a guard rejection or well-formedness failure on the extracted `<p:timing>` bytes collapses to one whole-tree [`diag::Diagnostic::InvalidStructure`] in this slice (see [`node::compile_timing_bytes`]'s own doc comment).
//! - **The `xenon timeline` CLI verb.** Not wired — there is no IR JSON to output yet (the point above), so a CLI command would have nothing meaningful to print.
#![forbid(unsafe_code)]

pub mod diag;
pub mod flatten;
pub mod node;
pub mod raw;
pub mod target;
pub mod time;
pub mod trigger;

#[cfg(test)]
mod test_support;
