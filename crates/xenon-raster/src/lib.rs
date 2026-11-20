//! xenon-raster: SPEC-05 Scene Graph and Raster.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! Two rendering paths landed side by side this iteration (see
//! `docs/PROGRESS.md` for why): [`raster::render_shape_boxes_png`] takes
//! `xenon_layout::geometry`'s no-rotation resolved rects straight to PNG
//! with no retained scene graph. [`render::render_scene_png`] is the
//! fuller path this iteration's brief targets: `xenon_layout::scene`'s
//! rotation-aware `ResolvedScene` -> a minimal retained scene graph
//! ([`scene`], `Group`/`Path` node kinds only) -> the [`backend::RasterBackend`]
//! trait (RN-REQ-18's normative shape) implemented by
//! [`backend::TinySkiaBackend`] -> the same pinned `png` encoder settings
//! (App K B.10). Every `Path` in both paths is literally a shape's
//! resolved bounding rectangle, stroked, never filled — no
//! `prstGeom`/`custGeom` evaluation (App K B.9), no glyphs, no color/fill
//! resolution (App K B.7) exist in this slice.
#![forbid(unsafe_code)]

pub mod backend;
pub mod emf;
pub mod gdip;
pub mod glyph;
pub mod image;
pub mod light3d;
mod light3d_tables;
pub mod placeholder;
pub mod raster;
pub mod render;
pub mod scene;
pub mod wmf;
