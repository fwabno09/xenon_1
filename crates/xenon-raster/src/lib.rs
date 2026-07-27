//! xenon-raster: SPEC-05 Scene Graph and Raster.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! Landed so far (raster v0 slice): shape-bounding-box PNG output
//! ([`raster::render_shape_boxes_png`]) over tiny-skia + the pinned `png`
//! encoder (App K B.10). No retained scene graph, no glyphs, no fills,
//! no `RasterBackend` trait abstraction yet (RN-REQ-18 — earns its keep
//! when a second backend exists).
#![forbid(unsafe_code)]

pub mod raster;
