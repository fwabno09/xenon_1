//! xenon-layout: SPEC-04 Layout Resolution and Text Shaping.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! Landed so far (raster v0 slice): the single rounding site
//! ([`math::round_emu`], App K B.46) and axis-aligned group-flatten
//! geometry resolution ([`geometry::resolve_shape_rects`], LR-A6). Text
//! shaping, style/theme resolution, autofit, and the preset-geometry
//! evaluator are not yet implemented.
#![forbid(unsafe_code)]

pub mod geometry;
pub mod math;
