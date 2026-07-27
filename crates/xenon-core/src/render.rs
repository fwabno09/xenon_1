//! First end-to-end wiring for this iteration's rendering-pipeline vertical
//! slice: real `.pptx` bytes + a part name -> resolved geometry
//! (`xenon-layout`) -> a rasterized PNG (`xenon-raster`). Deliberately
//! narrow plumbing for this slice, not SPEC-07's real public API (handles,
//! transactions, the frozen error catalog) — that lands with its own
//! ticket; this module exists so `examples/render_slide.rs` and this
//! iteration's corpus tests have one real, tested call site to share.

use xenon_layout::scene::{resolve_scene_with_chain, ResolvedScene};
use xenon_model::lift::lift_part;
use xenon_model::package::{Package, PackageError};
use xenon_opc::container::OpcLimits;
use xenon_raster::render::render_scene_png;
use xenon_xml::guard::XmlLimits;

use crate::presentation::{slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};

/// Relationship-type URI suffixes IO-A1's edges use to find a slide's
/// layout and a layout's master (both Transitional and Strict URI bases
/// share this leaf segment, same posture as `xenon-model::package`'s A14
/// role table — ISO/IEC-29500 Strict changes the host+path prefix, not
/// the leaf name).
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";
const SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";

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

/// The target part name of the first edge from `source` whose relationship
/// `Type` URI ends with `suffix` (Transitional/Strict-agnostic, see
/// [`SLIDE_LAYOUT_REL_SUFFIX`]'s doc comment) and that actually navigates
/// (`RelEdge::navigable_target` — dangling/self-loop/external excluded).
fn find_rel_target(package: &Package, source: &str, suffix: &str) -> Option<String> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
        .and_then(|e| e.navigable_target())
        .map(String::from)
}

/// Best-effort lift of a shape-bearing part by name: `None` on any failure
/// (missing part, parse error, no `p:cSld/p:spTree` spine, or the
/// internal-invariant lift error) rather than propagating — a missing or
/// malformed layout/master must degrade the placeholder chain, not fail
/// the whole render (same posture as `resolve_scene_with_chain`'s
/// `Option<&ShapeTree>` parameters).
fn try_lift_named_part(
    package: &Package,
    part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<xenon_model::tree::ShapeTree> {
    let part = package.part(part_name)?;
    let tree = part.xml(xml_limits).ok()?;
    let mut diags = Vec::new();
    lift_part(tree, part_name, &mut diags)
        .ok()
        .flatten()
        .map(|lifted| lifted.tree)
}

/// Like [`resolve_slide_scene`], but with placeholder xfrm **inheritance**
/// through the slide's slideLayout/slideMaster chain (IO-A1 navigation to
/// find them; [`xenon_layout::scene::resolve_scene_with_chain`] for the
/// matching/inheritance rule itself). A missing or unresolvable layout/
/// master degrades gracefully to no inheritance for that link, not an
/// error — same posture as [`slide_size_emu`]'s fallback default.
pub fn resolve_slide_scene_with_chain(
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

    let layout_name = find_rel_target(&package, part_name, SLIDE_LAYOUT_REL_SUFFIX);
    let layout_tree = layout_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));
    let master_name = layout_name
        .as_deref()
        .and_then(|ln| find_rel_target(&package, ln, SLIDE_MASTER_REL_SUFFIX));
    let master_tree = master_name
        .as_deref()
        .and_then(|n| try_lift_named_part(&package, n, &xml_limits));

    Ok(resolve_scene_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_tree.as_ref(),
        slide_w,
        slide_h,
    ))
}

/// Like [`render_slide_png`], but through [`resolve_slide_scene_with_chain`]
/// — placeholders inherit position/size from the layout/master chain
/// instead of being skipped when they carry no own `a:xfrm`.
pub fn render_slide_png_with_chain(
    pptx_bytes: &[u8],
    part_name: &str,
) -> Result<Vec<u8>, RenderSlideError> {
    let resolved = resolve_slide_scene_with_chain(pptx_bytes, part_name)?;
    render_scene_png(&resolved).map_err(|e| RenderSlideError::Raster(e.to_string()))
}
