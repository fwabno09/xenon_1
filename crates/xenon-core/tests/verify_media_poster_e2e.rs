//! SPEC-06's `unsupported-feature` registry row (spec06.tex: "construct
//! carried opaque/approximated (SPEC-15 grid, SPEC-05 RN-REQ-1a/1b,
//! SPEC-08 AC-REQ-4/6)"), wired end to end against real `.pptx` bytes for
//! its SPEC-05 RN-REQ-1a/1b / SPEC-17 MEDIA-REQ-3 "poster honesty"
//! image-poster sub-case -- reached through the *production* entry point
//! `xenon_core::verify::verify_document`, not by calling
//! `xenon_core::verify::collect_media_poster_diagnostics` or
//! `xenon_raster::render::classify_image_bytes` directly.
//!
//! Before this addition, a `p:pic` whose blip bytes fell back to
//! [`xenon_raster::placeholder::metafile_placeholder`]'s deterministic
//! EMF/WMF hatch (`xenon_raster::render::paint_scene`'s own real, shipped
//! placeholder-paint behavior -- see `crates/xenon-cli/tests/
//! media_emf_placeholder_cli.rs` for the real-CLI proof that placeholder
//! actually paints) produced **zero** diagnostics naming it: a rendered
//! frame could show the placeholder with no report-side trail at all.
//! This file proves the gap is closed.
//!
//! A later round extended the same bijection to the raster class's own
//! undecoded remainder: when `xenon_raster::render`'s decode dispatch
//! gained its unconditional final arm
//! ([`xenon_raster::placeholder::unrecognized_raster_placeholder`], the
//! RN-REQ-1b "bounded placeholder w/ correct rect + label" for
//! BMP/TIFF/WebP and truncated/corrupt bytes), the collector gained a
//! matching `raster:unrecognized` emission -- section 4 below pins it end
//! to end, and the real-PNG negative case (section 3) stays exactly as
//! strict as before: a shape that genuinely decodes must still report
//! nothing.
//!
//! **Why this file builds its own deck instead of reusing a `corpus/
//! 00_smoke/` fixture.** No shipped `00_smoke` fixture contains a `p:pic`
//! at all. The deck here is the real `tools/fixture-src/00_smoke/minimal`
//! package with **three parts substituted** (`[Content_Types].xml`,
//! `ppt/slides/_rels/slide1.xml.rels`, `ppt/slides/slide1.xml`) and **one
//! part added** (the media part itself) -- the same single/multi-part-
//! substitution construction `tests/verify_unsupported_feature_anim_effect_e2e.rs`
//! already uses for its own `unsupported-feature` deck, extended to cover
//! the extra parts a real embedded-image relationship needs (content-type
//! registration, the slide's own image relationship, the media bytes).
//! The minimal EMF/WMF byte constructions below are the identical,
//! independently-reproduced constructions `xenon_raster::placeholder`'s,
//! `xenon_raster::render`'s, and `crates/xenon-cli/tests/
//! media_emf_placeholder_cli.rs`'s own unit/integration tests already use
//! -- this workspace's established "no shared test module across separate
//! compilation units" posture (each of those files' own doc comments
//! states the identical reasoning), not independently invented bytes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::verify::verify_document;
use xenon_model::object_id::ObjectId;
use xenon_opc::writer::{compress_member, write_zip};
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Severity};
use xenon_verify::report::Report;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every member of `tools/fixture-src/00_smoke/minimal` except the three
/// this file's own tests rewrite (`[Content_Types].xml`,
/// `ppt/slides/_rels/slide1.xml.rels`, `ppt/slides/slide1.xml`).
const OTHER_MEMBERS: &[&str] = &[
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/theme/theme1.xml",
];

/// `[Content_Types].xml`, the real `minimal` fixture's own five entries
/// plus a `Default` for whatever media extension this deck's own picture
/// uses -- passed in so the EMF and WMF decks each register their own
/// real extension, matching what a real PowerPoint-authored package would
/// declare (not load-bearing for `Package::open`/`resolve_slide_images`
/// itself, which resolve by rel-graph target, not content type -- see
/// `xenon_model::package::Package::open`'s own part-collection loop,
/// which builds every zip member into a real `Part` before content types
/// are even parsed -- included anyway for a realistically-shaped fixture).
fn content_types_xml(media_ext: &str, media_content_type: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="{media_ext}" ContentType="{media_content_type}"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>
"#
    )
}

/// `ppt/slides/_rels/slide1.xml.rels`: the real `minimal` fixture's own
/// `rId1` slideLayout relationship, plus a new `rId2` image relationship
/// pointing at `media_target` (e.g. `"../media/image1.emf"`).
fn slide1_rels_xml(media_target: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{media_target}"/>
</Relationships>
"#
    )
}

/// One real `p:pic` (`p:cNvPr id="2"`), `a:blipFill/a:blip@r:embed="rId2"`,
/// positioned at a real, exact `a:xfrm` -- the one shape on this slide,
/// so every diagnostic in the report can only be about it.
const SLIDE_WITH_ONE_PICTURE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:pic>
        <p:nvPicPr>
          <p:cNvPr id="2" name="Poster"/>
          <p:cNvPicPr/>
          <p:nvPr/>
        </p:nvPicPr>
        <p:blipFill>
          <a:blip r:embed="rId2"/>
          <a:stretch><a:fillRect/></a:stretch>
        </p:blipFill>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="1828800"/>
            <a:ext cx="1828800" cy="914400"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
      </p:pic>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#;

/// A real, structurally self-consistent minimal EMF (`ENHMETAHEADER` +
/// `EMR_EOF`) -- byte-for-byte the same construction
/// `xenon_raster::placeholder`'s, `xenon_raster::render`'s, and
/// `crates/xenon-cli/tests/media_emf_placeholder_cli.rs`'s own tests use.
fn build_minimal_emf() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&1u32.to_le_bytes()); // iType = EMR_HEADER
    out.extend_from_slice(&88u32.to_le_bytes()); // nSize
    out.extend_from_slice(&[0u8; 16]); // rclBounds
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&2540i32.to_le_bytes());
    out.extend_from_slice(&2540i32.to_le_bytes()); // rclFrame
    out.extend_from_slice(b" EMF"); // dSignature
    out.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // nVersion
    out.extend_from_slice(&108u32.to_le_bytes()); // nBytes
    out.extend_from_slice(&2u32.to_le_bytes()); // nRecords
    out.extend_from_slice(&[0u8; 4]); // nHandles + sReserved
    out.extend_from_slice(&[0u8; 12]); // nDescription/offDescription/nPalEntries
    out.extend_from_slice(&[0u8; 16]); // szlDevice + szlMillimeters
    assert_eq!(out.len(), 88, "sanity: base ENHMETAHEADER is 88 bytes");
    out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
    out.extend_from_slice(&20u32.to_le_bytes()); // nSize
    out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
    out.extend_from_slice(&16u32.to_le_bytes()); // offPalEntries
    out.extend_from_slice(&20u32.to_le_bytes()); // nSizeLast
    assert_eq!(out.len(), 108, "sanity: header + EOF is 108 bytes total");
    out
}

/// A real, extracted bare-WMF header prefix -- the identical
/// `REAL_BARE_WMF_PREFIX` bytes `xenon_raster::placeholder`'s and
/// `xenon_raster::render`'s own tests use (confirmed real-file bytes, see
/// either module's own doc comment for provenance).
const REAL_BARE_WMF_PREFIX: [u8; 8] = [0x01, 0x00, 0x09, 0x00, 0x00, 0x03, 0xbc, 0x01];

/// A real, minimal, valid 2x2 opaque PNG -- the negative-case media part:
/// a real decode must never be mistaken for a metafile placeholder.
fn build_minimal_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 2);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("header");
    writer
        .write_image_data(&[10u8, 20u8, 30u8, 255u8].repeat(4))
        .expect("data");
    drop(writer);
    out
}

/// The real `minimal` package with `[Content_Types].xml`,
/// `ppt/slides/_rels/slide1.xml.rels`, and `ppt/slides/slide1.xml`
/// substituted, plus one new `ppt/media/{media_name}` part added.
fn build_pptx_with_one_picture(
    media_name: &str,
    media_ext: &str,
    media_content_type: &str,
    media_bytes: &[u8],
) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"[Content_Types].xml".to_vec(),
        content_types_xml(media_ext, media_content_type).as_bytes(),
    ));
    members.push(compress_member(
        b"ppt/slides/_rels/slide1.xml.rels".to_vec(),
        slide1_rels_xml(&format!("../media/{media_name}")).as_bytes(),
    ));
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        SLIDE_WITH_ONE_PICTURE.as_bytes(),
    ));
    members.push(compress_member(
        format!("ppt/media/{media_name}").into_bytes(),
        media_bytes,
    ));
    write_zip(&members).expect("write_zip assembles a valid container")
}

/// The identity `xenon-model` derives for slide-1's `p:cNvPr id="2"`
/// picture shape.
fn picture_object_id() -> ObjectId {
    ObjectId::derive_shape("/ppt/slides/slide1.xml", 2)
}

fn of_class(report: &Report, class: DiagnosticClass) -> Vec<&Diagnostic> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.class == class)
        .collect()
}

/// The bounds `SLIDE_WITH_ONE_PICTURE`'s own `a:xfrm` authors, verbatim
/// (top-level shape, no group ancestor, so device space == authored EMU).
const EXPECTED_GEOMETRY: GeometryEmu = GeometryEmu {
    x: 914_400,
    y: 1_828_800,
    cx: 1_828_800,
    cy: 914_400,
};

// ---------------------------------------------------------------------
// 1. The EMF case: a real EMF-backed picture produces a real
//    unsupported-feature diagnostic naming its class and bounds.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_an_emf_metafile_poster() {
    let pptx = build_pptx_with_one_picture(
        "image1.emf",
        "emf",
        "image/x-emf",
        &build_minimal_emf(),
    );
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    assert_eq!(report.document.slide_count, 1);
    assert_eq!(
        report.skipped_detectors,
        vec![
            "overflow:not_implemented",
            "font-substitution:not_implemented"
        ],
        "{:?}",
        report.skipped_detectors
    );

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "exactly one poster placeholder painted, so exactly one \
         unsupported-feature diagnostic must be reported (spec17.tex's \
         own marking-completeness bijection): {found:?}"
    );
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        picture_object_id(),
        "the diagnostic must be addressed to the real EMF-backed picture"
    );
    assert_eq!(
        d.geometry,
        Some(EXPECTED_GEOMETRY),
        "MEDIA-REQ-3 requires the placeholder's real bounds, not just its class"
    );
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            xenon_verify::json::JsonValue::str("metafile:emf")
        )],
        "spec17.tex's own diagnostics-binding table pins this exact \
         detail shape for the metafile sub-case: {detail:?}"
    );
    assert!(
        d.message.contains("metafile:emf") || d.message.to_lowercase().contains("emf"),
        "message should name the recognized class: {:?}",
        d.message
    );

    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 1);
}

// ---------------------------------------------------------------------
// 2. The WMF sibling case.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_a_wmf_metafile_poster() {
    let pptx = build_pptx_with_one_picture(
        "image1.wmf",
        "wmf",
        "image/x-wmf",
        &REAL_BARE_WMF_PREFIX,
    );
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(found.len(), 1, "{found:?}");
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(d.object_id, picture_object_id());
    assert_eq!(d.geometry, Some(EXPECTED_GEOMETRY));
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            xenon_verify::json::JsonValue::str("metafile:wmf")
        )]
    );

    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 1);
}

// ---------------------------------------------------------------------
// 3. The negative case: a real, decodable PNG picture must NOT produce
//    a media-poster unsupported-feature diagnostic -- a real decode is
//    not a placeholder.
// ---------------------------------------------------------------------

#[test]
fn verify_document_stays_silent_for_a_real_decoded_png_picture() {
    let pptx = build_pptx_with_one_picture(
        "image1.png",
        "png",
        "image/png",
        &build_minimal_png(),
    );
    let report = verify_document(&pptx).expect("verify");
    assert!(
        of_class(&report, DiagnosticClass::UnsupportedFeature).is_empty(),
        "a real, decodable PNG must never be reported as a poster \
         placeholder: {:?}",
        report.diagnostics
    );
    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 0);
    assert!(report.diagnostics.is_empty());
}

// ---------------------------------------------------------------------
// 4. The unrecognized-raster case (added alongside the raster decode
//    dispatch's own RN-REQ-1b final placeholder arm): a picture whose
//    bytes no shipped decoder or container sniff recognizes (here a
//    BMP-style blob -- BMP is still genuinely undecoded, and the blob is
//    the same "BM"-prefixed construction xenon-raster's own render tests
//    use) now paints the generic unrecognized-raster placeholder, so the
//    marking-completeness bijection requires exactly one diagnostic
//    naming it too.
// ---------------------------------------------------------------------

#[test]
fn verify_document_reports_unsupported_feature_for_an_unrecognized_raster_poster() {
    let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
    let pptx = build_pptx_with_one_picture("image1.bmp", "bmp", "image/bmp", &bmp_like);
    let report = verify_document(&pptx).expect("a real, well-formed deck must verify");

    let found = of_class(&report, DiagnosticClass::UnsupportedFeature);
    assert_eq!(
        found.len(),
        1,
        "exactly one poster placeholder painted, so exactly one \
         unsupported-feature diagnostic must be reported (spec17.tex's \
         own marking-completeness bijection): {found:?}"
    );
    let d = found[0];
    assert_eq!(d.severity, Severity::Info);
    assert_eq!(d.slide, 1);
    assert_eq!(
        d.object_id,
        picture_object_id(),
        "the diagnostic must be addressed to the real BMP-backed picture"
    );
    assert_eq!(
        d.geometry,
        Some(EXPECTED_GEOMETRY),
        "MEDIA-REQ-3 requires the placeholder's real bounds, not just its class"
    );
    let detail = d.detail.as_ref().expect("a detail dictionary is present");
    assert_eq!(
        detail,
        &vec![(
            "feature".to_string(),
            xenon_verify::json::JsonValue::str("raster:unrecognized")
        )],
        "the unrecognized-raster sub-case follows the same <class>:<sub-kind> \
         detail grammar as its shipped metafile sibling (see \
         collect_media_poster_diagnostics's own doc comment for the \
         judgment call): {detail:?}"
    );
    assert!(
        d.message.contains("raster:unrecognized"),
        "message should name the class: {:?}",
        d.message
    );

    assert_eq!(report.summary.errors, 0);
    assert_eq!(report.summary.warnings, 0);
    assert_eq!(report.summary.infos, 1);
    assert_eq!(report.diagnostics.len(), 1);
}

// ---------------------------------------------------------------------
// 5. The frozen `Engine::verify` surface carries it too.
// ---------------------------------------------------------------------

#[test]
fn engine_verify_json_carries_the_media_poster_unsupported_feature_for_the_same_deck() {
    let pptx = build_pptx_with_one_picture(
        "image1.emf",
        "emf",
        "image/x-emf",
        &build_minimal_emf(),
    );
    let blobs = [Blob {
        name: "document",
        bytes: &pptx,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("open the assembled deck");
    let json = engine.verify("{}").expect("verify must answer");

    assert_eq!(
        json.matches("\"class\":\"unsupported-feature\"").count(),
        1,
        "report_json: {json}"
    );
    assert!(json.contains("\"severity\":\"info\""));
    assert!(json.contains("\"feature\":\"metafile:emf\""));

    // Byte-for-byte identical to the bytes-in entry point, so the two
    // paths cannot drift.
    let direct = verify_document(&pptx).expect("verify").to_json_string();
    assert_eq!(json, direct);
}
