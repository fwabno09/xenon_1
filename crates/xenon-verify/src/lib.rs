//! xenon-verify: SPEC-06 Verification and Diagnostics.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! **This crate's state**: the DX-REQ-3..5/DX-REQ-19 Report/Diagnostic
//! type definitions, a hand-rolled canonical JSON writer ([`json`])
//! standing in for the still-unapproved `serde`/`serde_json` (see
//! `docs/PROGRESS.md`'s Blockers list), and **three** of spec06's nine
//! registry detector classes implemented here as pure functions over
//! `xenon-layout`'s real, already-shipped geometry resolution:
//! [`off_slide`], [`collision`] (DX-A2) and [`reading_order`] (DX-A4).
//! A fourth class, `broken-reference` (DX-A5), is emitted by
//! `xenon-core`'s own verify pass from the package-open-time rel-graph
//! walk rather than from a detector in this crate -- spec06's own DX-A6
//! paragraph describes exactly that split ("the detection site is
//! upstream but the reporting contract lives here").
//!
//! Each detector module's own doc comment quotes its registry rule
//! verbatim and records the spec self-contradictions it had to pick a
//! reading for; see also [`diagnostic`]'s and [`report`]'s module doc
//! comments for the report-shape contradictions. A fifth class,
//! `unsupported-script`, is now also implemented here
//! ([`unsupported_script`]) -- a real detector over `xenon-layout`'s own
//! script itemizer, not a mapping pass (see that module's own doc comment
//! for exactly what "LR-REQ-10 subset" was read to mean; the requirement
//! itself names no concrete script list anywhere in the specs). **Still
//! honestly unimplemented, not silently approximated**: the remaining
//! four classes (`overflow`, `contrast`, `font-substitution`,
//! `unsupported-feature`), the three oracles, hint computation beyond
//! `move_shape`/`reorder_z`, and the tolerance registry. `overflow` in
//! particular is blocked, not merely unstarted:
//! its registry rule is "recorded overflow extent > 0 **after autofit**",
//! and `xenon-layout`'s own crate doc comment lists autofit and vertical
//! line stacking among the things it does not implement, so no recorded
//! overflow extent exists anywhere in this workspace to threshold.
//!
//! **A16 report-size truncation is implemented** (Appendix H's A16 row;
//! spec06.tex "Report size accounting (A16 mechanics)"): the per-class
//! and total diagnostic ceilings, the deterministic drop order, and the
//! `truncated`/`dropped_counts` disclosure all live in [`report`]. What
//! that leaves open, stated rather than implied: the ceilings are the
//! spec's constants compiled in, not yet values read from a limits
//! profile; and the "10k-diagnostic fixture" the A16 row names as its
//! verifying test is a synthetic in-crate flood here, not a hostile
//! `.pptx` in the corpus -- no detector in this crate can yet emit
//! anything like that volume from a real document.
#![forbid(unsafe_code)]

/// SPEC-15 OOXML Feature Coverage Matrix: the machine grid's parser +
/// self-consistency checks. See the module's own doc comment for scope.
pub mod collision;
pub mod coverage;
pub mod diagnostic;
pub mod json;
pub mod off_slide;
pub mod reading_order;
pub mod report;
pub mod unsupported_script;
