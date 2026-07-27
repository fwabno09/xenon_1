//! First end-to-end wiring for this iteration's rendering-pipeline vertical
//! slice: real `.pptx` bytes + a part name -> resolved geometry
//! (`xenon-layout`) -> a rasterized PNG (`xenon-raster`). Deliberately
//! narrow plumbing for this slice, not SPEC-07's real public API (handles,
//! transactions, the frozen error catalog) — that lands with its own
//! ticket; this module exists so `examples/render_slide.rs` and this
//! iteration's corpus tests have one real, tested call site to share.

use xenon_layout::scene::ResolvedScene;
use xenon_model::lift::lift_part;
use xenon_model::package::{Package, PackageError};
use xenon_opc::container::OpcLimits;
use xenon_raster::render::render_scene_png;
use xenon_xml::guard::XmlLimits;

use crate::presentation::{slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};

/// The slide content type (App K A14 table row) — the filter
/// [`slide_part_names`] uses to enumerate slide-bearing parts.
pub const SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

/// This slice's failure classes. Not yet mapped to the frozen SPEC-07
/// error catalog (that mapping is a real public-API ticket); this is the
/// crate-internal rich form, same posture as the lower crates'
/// `*Error` enums.
#[derive(Debug)]
pub enum RenderSlideError {
    /// `Package::open` failed (container or required-structure class).
    Package(PackageError),
    /// The named part does not exist in the package.
    PartNotFound,
    /// The part parsed but has no `p:cSld/p:spTree` spine (not shape-
    /// bearing — e.g. not a slide/layout/master part).
    NotShapeBearing,
    /// The part's XML failed to parse.
    XmlParse(String),
    /// [`xenon_model::lift::lift_part`] hit its internal-invariant class.
    Lift(String),
    /// Rasterization failed (see [`xenon_raster::raster::RasterError`]).
    Raster(String),
}

impl core::fmt::Display for RenderSlideError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RenderSlideError::Package(e) => write!(f, "package open failed: {e}"),
            RenderSlideError::PartNotFound => write!(f, "part not found"),
            RenderSlideError::NotShapeBearing => write!(f, "part has no p:cSld/p:spTree spine"),
            RenderSlideError::XmlParse(detail) => write!(f, "XML parse failed: {detail}"),
            RenderSlideError::Lift(detail) => write!(f, "model lift failed: {detail}"),
            RenderSlideError::Raster(detail) => write!(f, "rasterization failed: {detail}"),
        }
    }
}

impl std::error::Error for RenderSlideError {}

/// Every slide-typed part name in the package (A14 content-type
/// classification), sorted.
///
/// **Recorded ordering note:** this sorts part names lexicographically,
/// which matches presentation order (`slide1.xml`, `slide2.xml`, …) for
/// every fixture this iteration exercises (single-digit slide counts).
/// True presentation order comes from `p:presentation/p:sldIdLst`'s `r:id`
/// sequence, which `xenon-model` does not yet expose (same gap as
/// [`crate::presentation`]'s scope note) — a future ticket's job, not
/// silently claimed here.
#[must_use]
pub fn slide_part_names(package: &Package) -> Vec<String> {
    let mut names: Vec<String> = package
        .parts()
        .iter()
        .filter(|p| {
            package
                .content_types()
                .content_type_of(p.name())
                .content_type()
                == Some(SLIDE_CONTENT_TYPE)
        })
        .map(|p| p.name().to_string())
        .collect();
    names.sort();
    names
}

/// Open `pptx_bytes` and resolve `part_name`'s geometry (the
/// `xenon-model` -> `xenon-layout` half of the pipeline, split out from
/// [`render_slide_png`] so callers — this crate's tests included — can
/// inspect the resolved scene directly instead of only decoded pixels).
/// Slide dimensions come from the officeDocument part's `p:sldSz` when
/// found, else the 16:9 default (see [`crate::presentation`]).
pub fn resolve_slide_scene(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<ResolvedScene, RenderSlideError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).map_err(RenderSlideError::Package)?;

    let (slide_w, slide_h) =
        slide_size_emu(&package, &xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let part = package
        .part(part_name)
        .ok_or(RenderSlideError::PartNotFound)?;
    let tree = part
        .xml(&xml_limits)
        .map_err(|e| RenderSlideError::XmlParse(e.to_string()))?;

    let mut diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut diags)
        .map_err(|e| RenderSlideError::Lift(format!("{e:?}")))?
        .ok_or(RenderSlideError::NotShapeBearing)?;

    Ok(xenon_layout::scene::resolve_scene(
        &lifted.tree,
        slide_w,
        slide_h,
    ))
}

/// Open `pptx_bytes`, resolve `part_name`'s geometry, and rasterize it to
/// PNG bytes under App K B.10's pinned encoder settings.
pub fn render_slide_png(pptx_bytes: &[u8], part_name: &str) -> Result<Vec<u8>, RenderSlideError> {
    let resolved = resolve_slide_scene(pptx_bytes, part_name)?;
    render_scene_png(&resolved).map_err(|e| RenderSlideError::Raster(e.to_string()))
}
