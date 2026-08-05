//! xenon-verify: SPEC-06 Verification and Diagnostics.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! **This crate's state**: a first, foundational slice --
//! the DX-REQ-3..5/DX-REQ-19 Report/Diagnostic type definitions, a
//! hand-rolled canonical JSON writer ([`json`]) standing in for the still-
//! unapproved `serde`/`serde_json` (see `docs/PROGRESS.md`'s Blockers
//! list), and exactly one real detector ([`off_slide`], DX-A1's off-slide
//! sibling) wired against `xenon-layout`'s real, already-shipped geometry
//! resolution. See [`diagnostic`]'s and [`report`]'s own module doc
//! comments for the specific spec self-contradictions this slice had to
//! pick a reading for -- everything else the spec assigns to this module
//! (the other eight detectors, the three oracles, hint computation beyond
//! `move_shape`, the tolerance registry, report truncation) is honestly
//! still unimplemented, not silently approximated.
#![forbid(unsafe_code)]

pub mod diagnostic;
pub mod json;
pub mod off_slide;
pub mod report;
/// SPEC-15 OOXML Feature Coverage Matrix: the machine grid's parser +
/// self-consistency checks. See the module's own doc comment for scope.
pub mod coverage;
