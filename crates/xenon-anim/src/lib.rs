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
//! - **Reads multi-condition OR-lists in full**: `p:stCondLst`/`p:prevCondLst`/`p:nextCondLst` each keep *every* `p:cond` child, in document order (not just the first) — [`node::CommonTimeNode::start_triggers`]/[`node::TimingContainer::nav_triggers`] are `Vec<Trigger>`, since OOXML's own semantics for these lists is "fires on the first satisfied condition among however many are listed" (real fixtures do author more than one — `Test_Examples/pptx/lo_sd_narration.pptx`'s own `stCondLst`, repeated verbatim across several `poi_*.pptx` fixtures too: `<p:cond delay="indefinite"/><p:cond evt="onBegin"><p:tn val="2"/></p:cond>`, "on click, OR when node 2 begins").
//!
//! Proven end-to-end (not just unit-tested) on a real found file:
//! `Test_Examples/pptx/poi_keyframes.pptx` (28 real `<p:timing>` slides,
//! `Test_Examples/README.md`'s own entry) — see
//! `crates/xenon-core/tests/anim_e2e.rs`.
//!
//! ## What this slice deliberately does NOT do (say plainly, not silently)
//!
//! - **AC-REQ-10 deterministic IR node-id assignment.** spec08.tex itself states two different schemes for this in the same document: the "IR full schema (normative)" table's `Node.id`, described as an `"n"`-plus-ordinal deterministic form, versus the "Self-contained core reference (v1.9)" section's own restatement, a path-shaped id (`t{slide}.{child-index chain}`, e.g. `t0.0.2.1`) — and the spec's own "Worked IR example" shows a third shape again (sequential `"t01"`, `"t02"`, `"t03"`, and so on, neither a dotted path nor a bare ordinal). This slice does not pick one: every node this crate produces is addressed only by its position in the returned [`node::TimingNode`] tree (Rust ownership), never by a string id, so nothing here is built on a guess between three disagreeing readings of the same normative section. A future slice implementing AC-REQ-10 needs a registry-disciplined reading of which of the three the spec actually means (or a spec fix reconciling them) before choosing one to build on — recorded here for `docs/PROGRESS.md`'s own "spec self-contradiction" flag lineage (the same posture flags (h)/(j)/(k)/(l)/(m) already document there).
//! - **The `assign(node, t0)` depth-first flattening pass** (absolute start-time accumulation: `Par` takes the max over children, `Seq` folds sequentially, `Behavior` emits then returns) — this module produces the parsed tree with each node's own relative dur/delay, not flattened absolute times.
//! - **Typed-vs-opaque effect classification** against `effects_set_v0`/`transitions_set_v0`. `p:animEffect@filter`, `p:anim@attrName`, and similar attributes are not parsed into typed fields at all; [`node::BehaviorNode::element`] carries only the behavior's own raw tag name.
//! - **IR JSON serialization and `ir_version`.** Nothing in this crate produces the Appendix E §3 JSON shape yet — [`node::TimingNode`] is an internal Rust tree, not a serializable IR object.
//! - **`p:transition`, `p:bldLst`, `media_deps` collection, percentage-of-parent time resolution, and `p:tgtEl`/`inkTgt` non-`spTgt` target kinds** — none of these are read yet (multi-condition OR-lists, formerly listed alongside these, are now read in full — see the bullet above), plus full dangling-`p:tn`-reference cross-checking against real authored `p:cTn@id`s elsewhere in the tree (only the structurally-absent case is diagnosed — see [`diag::Diagnostic::DanglingNodeReference`]).
//! - **The SEC-REQ-7 256-deep-nesting edge case's own "that one subtree opaque, the rest still compiles" granularity** — a guard rejection or well-formedness failure on the extracted `<p:timing>` bytes collapses to one whole-tree [`diag::Diagnostic::InvalidStructure`] in this slice (see [`node::compile_timing_bytes`]'s own doc comment).
//! - **The `xenon timeline` CLI verb.** Not wired — there is no IR JSON to output yet (the point above), so a CLI command would have nothing meaningful to print.
#![forbid(unsafe_code)]

pub mod diag;
pub mod node;
pub mod raw;
pub mod target;
pub mod time;
pub mod trigger;

#[cfg(test)]
mod test_support;
