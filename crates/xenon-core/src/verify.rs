//! SPEC-06's own "Interfaces" line ("Rust sketch as v1.5 (`verify()`,
//! `diagnostics_schema()`)") -- the first production `xenon-core` entry
//! point that actually calls into `xenon_verify`. `xenon-verify`'s own
//! top-level doc comment (as of its first slice) says plainly: "no CLI
//! `xenon verify` command exists, no production `xenon-core` function
//! calls into `xenon-verify` yet" -- only a dedicated integration test
//! (`tests/verify_off_slide_e2e.rs`) wired the pieces together by hand.
//! [`verify_document`] is that missing production entry point: real
//! `.pptx` bytes in, one real, multi-slide [`Report`] out, driving every
//! `xenon-model`/`xenon-layout`/`xenon-verify` step this crate already
//! ships -- for **every** slide-typed part in the deck's own presentation
//! order, not just a single-slide fixture (round 1's own test only ever
//! exercised one slide).
//!
//! **Later round**: the work is split in two so it can be reached from
//! both directions. [`verify_package`] is the real body, over an
//! already-open [`Package`]; [`verify_document`] is the bytes-in wrapper
//! that opens the package first. That split is what lets
//! [`crate::engine::Engine::verify`] -- App. L C.2's frozen
//! `verify(opts_json) -> report_json` -- run the same detectors against
//! the `Package` the `Engine` already holds, instead of the `Engine`
//! having to retain a whole second copy of the document's bytes and
//! re-open it on every call. No detector, no report field, and no
//! ordering rule changed in that split; the two behaviors are the same
//! code.
//!
//! **What is real here, precisely**: [`Package::open`], [`slide_size_emu`],
//! [`slide_order`]/[`slide_part_names`], [`lift_part`],
//! [`resolve_shape_rects`], and [`detect_off_slide`] are the exact same
//! functions every other production `xenon-core` entry point (`render.rs`,
//! `pdf.rs`) already calls -- this module is composition across slides
//! plus `Report` assembly, not a new algorithm.
//!
//! **What is still honestly missing** (this run's own scope line, not a
//! silent gap): every non-off-slide detector (8 of the 9 v0.1 classes);
//! every oracle (`semantic`/`geometry`/`perceptual` all report
//! `not_run: not_implemented` -- never a fabricated `ran` result);
//! `fontset_fp`/the input document's real SHA-256 (both hardcoded
//! `"unset"` -- SPEC-03's real IO-REQ-23 fingerprint already exists in
//! `xenon-opc`, this slice just does not wire it through yet); and A16
//! truncation. A per-slide XML-parse or lift failure degrades that one
//! slide to a `skipped_detectors` entry rather than failing the whole
//! document (see [`verify_document`]'s own doc comment) -- no real
//! 00_smoke fixture actually exercises that path (every slide in every
//! corpus fixture parses and lifts cleanly), so it is defensive, honestly
//! unproven-by-a-real-file code, not a claim this run tested it.

use xenon_layout::geometry::resolve_shape_rects;
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_verify::off_slide::detect_off_slide;
use xenon_verify::report::{DeterminismEnvelope, DocumentInfo, OracleSection, Oracles, Report};
use xenon_xml::guard::XmlLimits;

use crate::error::{map_package_error, XnError};
use crate::presentation::{slide_order, slide_size_emu, DEFAULT_SLIDE_H_EMU, DEFAULT_SLIDE_W_EMU};
use crate::render::slide_part_names;

/// SPEC-06's own "Rust sketch" `verify()`: open `pptx_bytes`, then run
/// [`verify_package`] over the resulting [`Package`].
///
/// Only [`Package::open`]'s own fatal class maps to `Err` -- the same
/// catalog boundary [`crate::engine::Engine::open`] already uses (both
/// call the same [`map_package_error`]). Everything past that point is
/// [`verify_package`], which cannot fail: SPEC-06's API-REQ-16 posture
/// (restated by App. L C.6.4: "content problems are never errors here")
/// means a defect *found in the document* is a diagnostic, never an
/// `Err`.
///
/// This is the bytes-in entry point, for callers that hold `.pptx` bytes
/// and nothing else (`crate::verify`'s own tests, and any future CLI
/// `xenon verify`). A caller that already has an open document -- notably
/// [`crate::engine::Engine::verify`] -- calls [`verify_package`] directly
/// instead, so the document is opened exactly once rather than re-read
/// from a retained second copy of its bytes.
pub fn verify_document(pptx_bytes: &[u8]) -> Result<Report, XnError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits)
        .map_err(|e| map_package_error("verify", &e))?;
    Ok(verify_package(&package, &xml_limits))
}

/// The real body of SPEC-06's `verify()`, over an already-open
/// [`Package`]: resolve geometry for every slide-typed part in
/// presentation order, run every detector this slice has (today:
/// off-slide alone -- DX-A1's sibling), and assemble one [`Report`].
/// Diagnostics from every slide pool into a single list before
/// [`Report::set_diagnostics`] sorts it, and `document.slide_count` is
/// the real presentation-order count (the same order
/// [`crate::engine::Engine::slide_count`] and `xenon render --all`
/// already address slides by), not just "however many slides the one
/// detector happened to touch".
///
/// A problem confined to *one* slide (an unparseable part, or the
/// detected-impossible [`xenon_model::lift::LiftError::Internal`] class)
/// degrades that slide to a named `skipped_detectors` entry
/// (`"off_slide:slide<N>:<cause>"`) instead of failing the whole document
/// -- SPEC-06's own partial-report posture (DX-INV-5's edge-case row: a
/// detector whose input turned out unusable is *listed*, never silently
/// absent, and never allowed to blank out every other slide's real
/// findings). A slide with no `cSld/spTree` spine at all ([`lift_part`]
/// returning `Ok(None)`) is not an error: there is nothing
/// geometry-shaped on it to check.
///
/// `xml_limits` is threaded in rather than defaulted internally, matching
/// every other `xenon-core` function that re-parses package parts
/// ([`slide_order`], [`slide_size_emu`]) -- App. L C.1's own resource-limit
/// rule is that limits are engine-wide and "fixed at `open`", so the
/// caller that opened the package is the one that knows them.
#[must_use]
pub fn verify_package(package: &Package, xml_limits: &XmlLimits) -> Report {
    let (slide_cx, slide_cy) =
        slide_size_emu(package, xml_limits).unwrap_or((DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));

    let names = slide_order(package, xml_limits).unwrap_or_else(|| slide_part_names(package));

    let mut diagnostics = Vec::new();
    let mut skipped_detectors = Vec::new();

    for (idx0, name) in names.iter().enumerate() {
        let slide_number = u32::try_from(idx0 + 1).unwrap_or(u32::MAX);
        let Some(part) = package.part(name) else {
            skipped_detectors.push(format!("off_slide:slide{slide_number}:part_missing"));
            continue;
        };
        let tree = match part.xml(xml_limits) {
            Ok(tree) => tree,
            Err(_) => {
                skipped_detectors.push(format!("off_slide:slide{slide_number}:xml_parse_failed"));
                continue;
            }
        };
        let mut lift_diags = Vec::new();
        let lifted = match lift_part(tree, name, &mut lift_diags) {
            Ok(Some(lifted)) => lifted,
            // No `cSld/spTree` spine: not a defect, just nothing for a
            // geometry detector to check on this part.
            Ok(None) => continue,
            Err(_) => {
                skipped_detectors.push(format!("off_slide:slide{slide_number}:lift_failed"));
                continue;
            }
        };
        let rects = resolve_shape_rects(&lifted.tree);
        diagnostics.extend(detect_off_slide(&rects, slide_cx, slide_cy, slide_number));
    }

    let mut report = Report::new(
        env!("CARGO_PKG_VERSION").to_string(),
        DeterminismEnvelope {
            engine: env!("CARGO_PKG_VERSION").to_string(),
            fontset_fp: "unset".to_string(),
            coverage_version: "0.1".to_string(),
            tolerances_version: "unset".to_string(),
        },
        DocumentInfo {
            slide_count: u32::try_from(names.len()).unwrap_or(u32::MAX),
            kind: "pptx",
            sha256: "unset".to_string(),
        },
        Oracles {
            semantic: OracleSection::not_run("not_implemented"),
            geometry: OracleSection::not_run("not_implemented"),
            perceptual: OracleSection::not_run("raster:false"),
        },
    );
    report.skipped_detectors = skipped_detectors;
    report.set_diagnostics(diagnostics);
    report
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn corpus_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    fn corpus_pptx(name: &str) -> Vec<u8> {
        fs::read(corpus_path(name)).unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
    }

    /// Real end-to-end proof, single-slide fixture: the one real,
    /// on-slide shape produces zero diagnostics and the envelope reports
    /// the correct real slide count.
    #[test]
    fn verify_document_real_ascii_text_fixture_is_clean() {
        let bytes = corpus_pptx("ascii-text.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 1);
        assert!(report.diagnostics.is_empty());
        assert_eq!(report.summary.errors, 0);
        assert!(report.skipped_detectors.is_empty());
    }

    /// Real end-to-end proof, the shapeless multi-slide fixture: proves
    /// `verify_document` actually iterates every presentation-order slide
    /// (not just the first), reporting the real `document.slide_count`
    /// even when every slide is empty.
    #[test]
    fn verify_document_real_three_slide_fixture_reports_three_slides_and_stays_clean() {
        let bytes = corpus_pptx("three-slides.pptx");
        let report = verify_document(&bytes).expect("verify a real, well-formed fixture");
        assert_eq!(report.document.slide_count, 3);
        assert!(report.diagnostics.is_empty());
        assert!(report.skipped_detectors.is_empty());
    }

    /// `Package::open`'s own fatal class (garbage, non-ZIP bytes) must
    /// surface as a mapped `XnError`, the same catalog boundary
    /// `Engine::open` uses -- not a panic, not a silently empty report.
    #[test]
    fn verify_document_maps_garbage_bytes_to_a_catalog_error() {
        let bytes = b"this is not a zip file at all, just text".to_vec();
        let err = verify_document(&bytes).expect_err("garbage bytes must not verify");
        assert_eq!(err.name(), "E_NOT_OPC");
    }
}
