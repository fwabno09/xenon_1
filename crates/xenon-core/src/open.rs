//! `xenon open <file>` composition (SPEC-11 command reference:
//! `xenon open <file>` -- validates; summary line or JSON `{slides, parts,
//! variant}`; exit 0/2).
//!
//! Lives in `xenon-core`, not `xenon-cli`, for the exact reason
//! [`crate::render::CliRenderError`]'s own doc comment already states for
//! `render`: `xenon-cli`'s `Cargo.toml` only allows a dependency edge to
//! `xenon-core` (`crates/xenon-core/tests/layer_check.rs`, ARCH-REQ-1), so
//! the CLI crate cannot reach `xenon-model`/`xenon-opc`/`xenon-xml` to call
//! `Package::open` itself; and CLI-INV-1 ("no capability of its own") means
//! this open-and-summarize composition belongs in the engine, not the thin
//! wrapper. `xenon-cli`'s own `run_open` does nothing but call
//! [`open_summary`], map the result/error to an exit code, and format it.

use xenon_model::package::{OoxmlVariant, Package, PackageError};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// `xenon-core`'s own re-expression of [`OoxmlVariant`] (SPEC-03
/// `Part.variant`, IO-REQ-14/19), so `xenon-cli` can name the fact `xenon
/// open` reports without a dependency edge on `xenon-model` (ARCH-REQ-1) --
/// the same "wrap, don't leak a lower-crate type name across the edge"
/// posture already used for [`crate::render::RenderSlideError`]/
/// [`crate::render::CliRenderError`] wrapping `PackageError` itself (those
/// two do re-export the model type by value inside their own enum, since
/// their callers only ever match the wrapping variant, never the model type
/// by name -- `PackageVariant` goes one step further and redefines its own
/// three cases so `xenon-cli` never even sees `OoxmlVariant` in a type
/// position).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageVariant {
    Transitional,
    Strict,
    /// Not applicable -- SPEC-03's own documented case for OPC
    /// infrastructure parts and unparseable content (see
    /// [`OoxmlVariant::Na`]'s doc comment for the exact set).
    Na,
}

impl core::fmt::Display for PackageVariant {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PackageVariant::Transitional => "Transitional",
            PackageVariant::Strict => "Strict",
            PackageVariant::Na => "NA",
        })
    }
}

impl From<OoxmlVariant> for PackageVariant {
    fn from(v: OoxmlVariant) -> Self {
        match v {
            OoxmlVariant::Transitional => PackageVariant::Transitional,
            OoxmlVariant::Strict => PackageVariant::Strict,
            OoxmlVariant::Na => PackageVariant::Na,
        }
    }
}

/// `xenon open`'s summary fact set -- exactly SPEC-11's own `{slides,
/// parts, variant}` citation, nothing added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSummary {
    /// Slide count, in [`crate::presentation::slide_order`]'s resolved
    /// presentation order when it resolves, falling back to
    /// [`crate::render::slide_part_names`]'s lexicographic count otherwise
    /// -- the identical fallback [`crate::render::render_slide_by_index`]'s
    /// own private `ordered_slide_part_names` helper already uses (that
    /// helper is not `pub`, so this module re-composes the same two-call
    /// recipe rather than depending on it -- see this module's own
    /// `slides_len` for the one-line reuse).
    pub slides: usize,
    /// Real (non-quarantined) part count, [`Package::parts`]'s own length
    /// (IO-INV-5 member order; duplicate members count once per
    /// SPEC-03's "last wins content" rule -- `parts()` already reflects
    /// that, one `Part` per lookup-form name).
    pub parts: usize,
    /// The officeDocument part's own [`PackageVariant`] -- SPEC-03 records
    /// `Part.variant` per part, not per package, so this reports the one
    /// part that gates package-open in the first place (IO-A1 step 4) as
    /// the deck's representative variant. A package that legitimately
    /// mixes Transitional and Strict parts is a real but pathological case
    /// SPEC-11's own `{slides, parts, variant}` citation does not name a
    /// resolution rule for; this is a CLI-level judgment call, not a spec
    /// citation, and is recorded here rather than silently picked.
    /// `PackageVariant::Na` when the officeDocument edge or part
    /// unexpectedly can't be resolved even after `Package::open` already
    /// succeeded (defensive; not reachable through `Package::open`'s own
    /// documented postconditions, since a successfully opened package
    /// always has a navigable officeDocument edge to an existing part).
    pub variant: PackageVariant,
}

/// [`Package::open`] failure, surfaced typed for `xenon-cli`'s own
/// exit-code mapping -- wraps [`PackageError`] rather than re-deriving its
/// own catalog, since `PackageError`'s own `Display` already emits the
/// `E_*` name CLI-REQ-2 requires on stderr (`E_MALFORMED_REQUIRED: ...`, or
/// the wrapped `ContainerError`'s own `E_NOT_OPC`/`E_ENCRYPTED`/
/// `E_RESOURCE`).
#[derive(Debug)]
pub struct CliOpenError(PackageError);

impl core::fmt::Display for CliOpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CliOpenError {}

impl CliOpenError {
    /// The API-REQ-27 `error-0.1` JSON record for this failure (SPEC-11's
    /// own "Self-contained machine-output contract": under `--json`, a
    /// failed operation's error record belongs on stdout as its own JSON
    /// document -- this module's own top-of-file doc comment used to name
    /// that as a real, separately-tracked gap for `xenon open --json`
    /// specifically, before this method existed to close it). Goes through
    /// the same [`crate::error::map_package_error`] catalog mapping every
    /// other `Package::open` failure in this crate already uses
    /// ([`crate::engine::Engine::open`], [`crate::verify::verify_document`]),
    /// stage `"open"` since this failure IS `Package::open`'s own -- the
    /// same stage string `Engine::open`'s own call site already uses for
    /// the identical failure.
    #[must_use]
    pub fn record(&self) -> String {
        crate::error::map_package_error("open", &self.0)
            .record()
            .to_string()
    }
}

/// Open `pptx_bytes` and compute [`OpenSummary`] -- the entire `xenon open`
/// composition; `xenon-cli`'s own `run_open` does nothing but call this,
/// map `Ok`/`Err` to an exit code, and format the result (CLI-INV-1).
pub fn open_summary(pptx_bytes: &[u8]) -> Result<OpenSummary, CliOpenError> {
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits).map_err(CliOpenError)?;

    let slides = slides_len(&package, &xml_limits);
    let parts = package.parts().len();
    let variant = office_document_variant(&package, &xml_limits);

    Ok(OpenSummary {
        slides,
        parts,
        variant,
    })
}

/// [`crate::presentation::slide_order`]'s resolved count, falling back to
/// [`crate::render::slide_part_names`]'s lexicographic count -- the same
/// recipe `crate::render`'s own private `ordered_slide_part_names` helper
/// already composes for the render entry points, re-composed here from the
/// two `pub` calls it itself uses (that helper is private to `render.rs`,
/// so this is a deliberate, documented duplication of a two-line
/// composition, not a divergent count).
fn slides_len(package: &Package, limits: &XmlLimits) -> usize {
    crate::presentation::slide_order(package, limits)
        .unwrap_or_else(|| crate::render::slide_part_names(package))
        .len()
}

/// The officeDocument part's own [`PackageVariant`], or [`PackageVariant::Na`]
/// if -- defensively, not expected on a package `Package::open` already
/// accepted -- the edge or its target part cannot be re-resolved.
fn office_document_variant(package: &Package, limits: &XmlLimits) -> PackageVariant {
    package
        .rel_graph()
        .office_document()
        .and_then(|edge| edge.navigable_target())
        .and_then(|name| package.part(name))
        .map(|part| PackageVariant::from(part.variant(limits)))
        .unwrap_or(PackageVariant::Na)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;

    fn corpus_path(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    #[test]
    fn open_summary_reports_exact_slide_and_part_counts_on_three_slides_fixture() {
        // ORDER/STRUCTURE, not just presence: this fixture's own
        // `[Content_Types].xml, _rels/.rels, ppt/presentation.xml,
        // ppt/_rels/presentation.xml.rels, ppt/slideLayouts/slideLayout1.xml
        // (+its .rels), ppt/slideMasters/slideMaster1.xml (+its .rels),
        // ppt/slides/{slide1,slide2,slide3}.xml (+ 3 .rels),
        // ppt/theme/theme1.xml` is exactly 15 real package members
        // (independently re-verified this run via
        // `System.IO.Compression.ZipFile`'s own entry listing -- not just
        // trusted from an older doc-comment count), and its own
        // `p:sldIdLst` names exactly 3 slides.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let summary = open_summary(&bytes).expect("three-slides.pptx opens");
        assert_eq!(summary.slides, 3, "three-slides.pptx has 3 p:sldId entries");
        assert_eq!(summary.parts, 15, "three-slides.pptx has 15 real parts");
        assert_eq!(
            summary.variant,
            PackageVariant::Transitional,
            "three-slides.pptx's ppt/presentation.xml uses Transitional namespaces"
        );
    }

    #[test]
    fn open_summary_reports_exact_slide_and_part_counts_on_minimal_fixture() {
        // A second, independent real fixture (1 slide, 11 parts) -- catches
        // any coincidence specific to the three-slide fixture's own
        // numbering, same "don't trust a single fixture" discipline
        // `presentation.rs`'s own test suite already follows.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let summary = open_summary(&bytes).expect("minimal.pptx opens");
        assert_eq!(summary.slides, 1, "minimal.pptx has exactly one slide");
        assert_eq!(summary.parts, 11, "minimal.pptx has 11 real parts");
        assert_eq!(summary.variant, PackageVariant::Transitional);
    }

    #[test]
    fn open_summary_reports_a_different_slide_count_than_part_count() {
        // Not just presence: `slides` and `parts` must be independently
        // wired to their own two source facts, not the same count copied
        // into both fields (a mistake that would only be caught by a
        // fixture where the two numbers genuinely differ, which
        // three-slides.pptx -- 3 slides, 15 parts -- and minimal.pptx -- 1
        // slide, 11 parts -- both already are, but this test pins the
        // *inequality* itself as the property under test rather than
        // relying on the two counts-tests above to imply it).
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let summary = open_summary(&bytes).expect("three-slides.pptx opens");
        assert_ne!(
            summary.slides, summary.parts,
            "slides and parts must be independently computed facts"
        );
    }

    #[test]
    fn open_summary_returns_a_package_error_for_bytes_that_are_not_a_zip_at_all() {
        let bytes = b"not a zip file at all".to_vec();
        let err = open_summary(&bytes).expect_err("garbage bytes must not open");
        let msg = err.to_string();
        assert!(
            msg.starts_with("E_NOT_OPC") || msg.contains("E_NOT_OPC"),
            "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {msg}"
        );
    }

    #[test]
    fn package_variant_display_matches_spec_text_exactly() {
        // SPEC-11's own citation names the three-way enum inline as
        // "Transitional | Strict | NA" -- pin the exact strings, not just
        // that some string comes out, so a future refactor can't silently
        // rename e.g. "NA" to "Na" or "N/A" and still pass a looser test.
        assert_eq!(PackageVariant::Transitional.to_string(), "Transitional");
        assert_eq!(PackageVariant::Strict.to_string(), "Strict");
        assert_eq!(PackageVariant::Na.to_string(), "NA");
    }
}
