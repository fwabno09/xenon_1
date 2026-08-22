//! Package-open suite (start of the W4 lift): parts materialize from the
//! xenon-opc container in member order (SPEC-03 data-structure table:
//! `OpcPackage.parts` input member order preserved), `[Content_Types].xml`
//! parses through the xenon-xml front door into the IO-A8 map (overrides
//! win; extension defaults are the single case-insensitive comparison),
//! and `Part.xml` is a lazy `OnceCell<RawTree>` (IO-REQ-13) that is
//! droppable-after-lift (IO-REQ-16) while `Part.bytes` stays the
//! serialization authority (IO-REQ-6).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::content_types::{ContentTypeMap, CtResolution};
use xenon_model::diag::{Diagnostic, InvalidValueHandling};
use xenon_model::package::{OoxmlVariant, Package, PackageError};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawTree, XmlError};

fn corpus_deck(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).expect("corpus deck exists")
}

fn open(bytes: &[u8]) -> Result<Package, PackageError> {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default())
}

/// Deterministic stored-only single-disk ZIP (same shape as the xenon-opc
/// suites' builder, data honest, method 0 everywhere).
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

/// The smallest package the fatal gates accept, plus extra members.
fn tiny_pkg(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
    ];
    members.extend_from_slice(extra);
    build_zip(&members)
}

fn parse_ct(bytes: &[u8]) -> (ContentTypeMap, Vec<Diagnostic>) {
    let tree = RawTree::parse(bytes, &XmlLimits::default()).expect("test CT parses");
    ContentTypeMap::from_tree(&tree)
}

// ---------------------------------------------------------------- corpus

#[test]
fn minimal_fixture_opens_with_parts_in_member_order() {
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    // 11 part sources went into the fixture (build_smoke_fixtures.ps1
    // writes file members only); member order is CD order (IO-INV-5).
    assert_eq!(pkg.parts().len(), 11);
    assert!(pkg.quarantined().is_empty());
    assert!(pkg.part("/[Content_Types].xml").is_some());
    assert!(pkg.part("/ppt/presentation.xml").is_some());
    assert!(pkg.part("/ppt/slides/slide1.xml").is_some());
    // Zero diagnostics on the clean fixture (its manifest's expectation).
    assert!(
        pkg.diagnostics().is_empty(),
        "unexpected diagnostics: {:?}",
        pkg.diagnostics()
    );
}

#[test]
fn minimal_content_types_resolve_per_io_a8() {
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let ct = pkg.content_types();
    // Override wins for the presentation part.
    match ct.content_type_of("/ppt/presentation.xml") {
        CtResolution::Override(v) => assert_eq!(
            v,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"
        ),
        other => panic!("expected override resolution, got {other:?}"),
    }
    // Extension default covers the rels parts.
    match ct.content_type_of("/_rels/.rels") {
        CtResolution::Default(v) => {
            assert_eq!(
                v,
                "application/vnd.openxmlformats-package.relationships+xml"
            );
        }
        other => panic!("expected default resolution, got {other:?}"),
    }
    // No mapping at all: Unknown — part preserved as opaque baggage.
    assert!(matches!(
        ct.content_type_of("/media/blob.bin"),
        CtResolution::Unknown
    ));
}

// ------------------------------------------------------------ IO-A8 edges

#[test]
fn override_wins_over_extension_default() {
    let (ct, diags) = parse_ct(
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.test.slide+xml"/>
</Types>"#,
    );
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert!(matches!(
        ct.content_type_of("/ppt/slides/slide1.xml"),
        CtResolution::Override("application/vnd.test.slide+xml")
    ));
}

#[test]
fn extension_default_matches_case_insensitively() {
    // SPEC-03 §Part-name normalization: extension matching for defaults is
    // THE single case-insensitive comparison (worked example: png / .PNG).
    let (ct, diags) = parse_ct(
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="png" ContentType="image/png"/>
</Types>"#,
    );
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert!(matches!(
        ct.content_type_of("/ppt/media/image1.PNG"),
        CtResolution::Default("image/png")
    ));
}

#[test]
fn case_differing_duplicate_defaults_first_wins_with_diagnostic() {
    // IO-A8 edge rule: "two Defaults for one extension differing only by
    // case (first wins, diagnostic)".
    let (ct, diags) = parse_ct(
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="XML" ContentType="text/xml"/>
</Types>"#,
    );
    assert!(matches!(
        ct.content_type_of("/a.xml"),
        CtResolution::Default("application/xml")
    ));
    assert_eq!(
        diags,
        vec![Diagnostic::DuplicateDefault {
            extension: String::from("XML"),
        }]
    );
    // Both rows are preserved verbatim (round-trip is part-granular).
    assert_eq!(ct.defaults().len(), 2);
}

#[test]
fn override_for_missing_part_is_kept_verbatim_without_diagnostic() {
    // IO-A8 edge rule: "override for a part that doesn't exist (kept
    // verbatim; harmless)".
    let ct_xml: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/ghost.xml" ContentType="application/vnd.test+xml"/>
</Types>"#;
    let zip = build_zip(&[
        ("[Content_Types].xml", ct_xml),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
    ]);
    let pkg = open(&zip).expect("package opens");
    assert!(pkg
        .content_types()
        .overrides()
        .iter()
        .any(|o| o.part_name == "/ppt/ghost.xml"));
    assert!(
        pkg.diagnostics().is_empty(),
        "unexpected diagnostics: {:?}",
        pkg.diagnostics()
    );
}

// ------------------------------------------------------------ fatal gates

#[test]
fn missing_content_types_is_fatal_malformed_required() {
    // SPEC-03 error classes: "missing content types" is fatal;
    // edge table row: E_MALFORMED_REQUIRED.
    let zip = build_zip(&[("_rels/.rels", PKG_RELS), ("ppt/presentation.xml", b"<x/>")]);
    assert!(matches!(
        open(&zip),
        Err(PackageError::MalformedRequired { .. })
    ));
}

#[test]
fn unparseable_content_types_is_fatal_malformed_required() {
    let zip = build_zip(&[
        ("[Content_Types].xml", b"not xml at all"),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
    ]);
    assert!(matches!(
        open(&zip),
        Err(PackageError::MalformedRequired { .. })
    ));
}

#[test]
fn container_failures_pass_through_typed() {
    assert!(matches!(
        open(b"not a zip"),
        Err(PackageError::Container(_))
    ));
}

// ------------------------------------------------------- lazy Part.xml

#[test]
fn part_xml_is_lazy_and_parses_once() {
    // IO-REQ-13: lazily parsed; the OnceCell materializes on first access
    // and later accesses return the same tree.
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let slide = pkg.part("/ppt/slides/slide1.xml").expect("slide part");
    assert!(
        !slide.xml_parsed(),
        "open() must not eagerly parse slide XML (IO-REQ-13)"
    );
    let limits = XmlLimits::default();
    let first = slide.xml(&limits).expect("slide parses") as *const RawTree;
    assert!(slide.xml_parsed());
    let second = slide.xml(&limits).expect("slide parses") as *const RawTree;
    assert!(std::ptr::eq(first, second), "parse happens exactly once");
}

#[test]
fn part_xml_goes_through_the_guard_front_door() {
    // SEC-REQ-2: the lazy parse path uses the same enforced front door —
    // a DTD in a part surfaces as a Guard error, quick-xml never runs.
    let zip = tiny_pkg(&[("ppt/hostile.xml", b"<!DOCTYPE x [<!ENTITY a \"b\">]><x/>")]);
    let pkg = open(&zip).expect("package opens (lift is lazy)");
    let part = pkg.part("/ppt/hostile.xml").expect("part present");
    assert!(matches!(
        part.xml(&XmlLimits::default()),
        Err(XmlError::Guard(_))
    ));
    assert!(!part.xml_parsed(), "failed parses cache nothing");
}

#[test]
fn drop_xml_releases_the_tree_and_keeps_the_bytes() {
    // IO-REQ-16: raw trees are droppable-after-lift; Part.bytes is the
    // serialization authority and never dropped (IO-REQ-6).
    let mut pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let limits = XmlLimits::default();
    let name = "/ppt/slides/slide1.xml";
    let before = {
        let part = pkg.part(name).expect("slide part");
        part.xml(&limits).expect("slide parses");
        assert!(part.xml_parsed());
        part.bytes().to_vec()
    };
    let part = pkg.part_mut(name).expect("slide part");
    part.drop_xml();
    assert!(!part.xml_parsed());
    assert_eq!(part.bytes(), before.as_slice(), "bytes are never dropped");
    // And the tree is re-materializable on demand (IO-A5 step 3 shape).
    assert!(part.xml(&limits).is_ok());
}

// ------------------------------------------------- duplicates, quarantine

#[test]
fn duplicate_part_name_last_wins_with_diagnostic_both_kept() {
    // SPEC-03 edge table: "Duplicate member name (same part): last wins
    // content; both recorded; duplicate-part warn".
    let zip = tiny_pkg(&[
        ("ppt/extra.xml", b"<first/>"),
        ("ppt/extra.xml", b"<second/>"),
    ]);
    let pkg = open(&zip).expect("package opens");
    let part = pkg.part("/ppt/extra.xml").expect("part present");
    assert_eq!(part.bytes(), b"<second/>", "last wins content");
    assert_eq!(
        pkg.parts()
            .iter()
            .filter(|p| p.name() == "/ppt/extra.xml")
            .count(),
        2,
        "both members stay recorded for round-trip"
    );
    assert!(pkg.diagnostics().iter().any(|d| matches!(
        d,
        Diagnostic::DuplicatePartName { name } if name == "/ppt/extra.xml"
    )));
}

#[test]
fn quarantined_member_never_becomes_a_part_bytes_preserved() {
    // SPEC-03 edge table: "Member name ../evil: entry quarantined (never a
    // filesystem path anywhere); part inaccessible by name; bytes preserved
    // for round-trip" (SEC-REQ-3).
    let zip = tiny_pkg(&[("../evil", b"payload")]);
    let pkg = open(&zip).expect("package opens");
    assert!(pkg.parts().iter().all(|p| !p.name().contains("evil")));
    assert_eq!(pkg.quarantined().len(), 1);
    assert_eq!(pkg.quarantined()[0].name_raw, b"../evil");
    assert_eq!(
        pkg.quarantined()[0].bytes.as_deref(),
        Some(b"payload".as_slice())
    );
}

// -------------------------------------------------- Part.variant (IO-REQ-14)

#[test]
fn transitional_part_reports_transitional_variant() {
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let slide = pkg.part("/ppt/slides/slide1.xml").expect("slide part");
    assert_eq!(
        slide.variant(&XmlLimits::default()),
        OoxmlVariant::Transitional
    );
}

#[test]
fn strict_namespace_part_reports_strict_variant() {
    // Same Strict URIs lift.rs's own strict_namespace_slide_lifts test
    // uses (lift_p0.rs) -- the read posture and the variant fact must
    // agree on what counts as Strict.
    let strict_slide: &[u8] = br#"<p:sld xmlns:a="http://purl.oclc.org/ooxml/drawingml/main" xmlns:p="http://purl.oclc.org/ooxml/presentationml/main"><p:cSld><p:spTree/></p:cSld></p:sld>"#;
    let zip = tiny_pkg(&[("ppt/slides/slideS.xml", strict_slide)]);
    let pkg = open(&zip).expect("package opens");
    let slide = pkg
        .part("/ppt/slides/slideS.xml")
        .expect("strict slide part");
    assert_eq!(slide.variant(&XmlLimits::default()), OoxmlVariant::Strict);
}

#[test]
fn infrastructure_part_reports_na_variant() {
    // [Content_Types].xml uses the OPC content-types namespace, which is
    // invariant across Transitional/Strict -- never a PML/DML/rel URI, so
    // this is the documented Na case, not a missed detection.
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let ct = pkg
        .part("/[Content_Types].xml")
        .expect("content types part");
    assert_eq!(ct.variant(&XmlLimits::default()), OoxmlVariant::Na);
}

#[test]
fn unparseable_part_reports_na_variant_without_caching() {
    // Mirrors part_xml_goes_through_the_guard_front_door: a Guard failure
    // must not be silently promoted to a guessed Transitional, and must
    // not poison the OnceCell (same "failed parses cache nothing" rule
    // xml() already holds).
    let zip = tiny_pkg(&[("ppt/hostile.xml", b"<!DOCTYPE x [<!ENTITY a \"b\">]><x/>")]);
    let pkg = open(&zip).expect("package opens");
    let part = pkg.part("/ppt/hostile.xml").expect("part present");
    assert_eq!(part.variant(&XmlLimits::default()), OoxmlVariant::Na);
    assert!(
        !part.xml_parsed(),
        "failed parses cache nothing, same as xml()"
    );
}

// --------------------------------------------- A14 role/type mismatch

const PRES_RELS_WITH_SLIDE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#;

#[test]
fn role_type_mismatch_emits_invalid_value_naming_both() {
    // A14 worked example (SPEC-03 content-types section): slide2.xml's
    // role (from the presentation's rel) is "slide", but with no Override
    // it resolves to the generic "application/xml" extension default --
    // a mismatch, diagnosed naming both facts.
    let zip = tiny_pkg(&[
        ("ppt/_rels/presentation.xml.rels", PRES_RELS_WITH_SLIDE),
        ("ppt/slides/slide2.xml", b"<p:sld/>"),
    ]);
    let pkg = open(&zip).expect("package opens");
    let expected = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
    assert!(
        pkg.diagnostics().iter().any(|d| matches!(
            d,
            Diagnostic::InvalidValue { part, attr, raw, handling, detail, .. }
                if detail.contains("/ppt/slides/slide2.xml")
                    && detail.contains("\"slide\"")
                    && detail.contains("application/xml")
                    && detail.contains(expected)
                    && part == "/ppt/slides/slide2.xml"
                    && attr == "Default/@ContentType"
                    && raw == "application/xml"
                    && *handling == InvalidValueHandling::AttributeIgnoredDefaultUsed
        )),
        "expected a role/type mismatch diagnostic; got {:?}",
        pkg.diagnostics()
    );
}

#[test]
fn role_type_match_emits_no_diagnostic() {
    // Same shape, but with the correct Override -- no mismatch.
    let ct_xml: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;
    let zip = build_zip(&[
        ("[Content_Types].xml", ct_xml),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
        ("ppt/_rels/presentation.xml.rels", PRES_RELS_WITH_SLIDE),
        ("ppt/slides/slide2.xml", b"<p:sld/>"),
    ]);
    let pkg = open(&zip).expect("package opens");
    assert!(
        pkg.diagnostics().is_empty(),
        "correctly declared type must not trigger A14; got {:?}",
        pkg.diagnostics()
    );
}

#[test]
fn role_outside_p0_table_is_not_checked() {
    // A rel type whose role isn't in ROLE_CONTENT_TYPES (e.g. a
    // hyperlink) must not be judged even though its declared type is
    // generic -- "not yet checked", not "exempt by design".
    let rels: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="other.xml"/>
</Relationships>"#;
    let zip = tiny_pkg(&[
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/other.xml", b"<x/>"),
    ]);
    let pkg = open(&zip).expect("package opens");
    assert!(
        pkg.diagnostics().is_empty(),
        "role outside the P0 table must not be checked; got {:?}",
        pkg.diagnostics()
    );
}

// ------------------------------------------------- IO-REQ-23 fingerprint

/// `sha256sum` (GNU coreutils -- a wholly separate implementation from the
/// RustCrypto `sha2` crate `Package::open` uses under the hood) run
/// directly against the checked-in fixture file, independent of anything
/// in this repo's own Rust code. If `Package::open`'s fingerprint ever
/// drifted from "SHA-256 of the exact bytes on disk" -- say, hashing the
/// inflated/reassembled parts instead of the original stream, or a
/// truncated slice of it -- this is the value that would catch it, since
/// it was never derived from this codebase's own hashing path.
#[test]
fn fingerprint_matches_independently_computed_sha256_of_the_real_file() {
    let minimal = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    assert_eq!(
        minimal.input_sha256(),
        "2ccc090242bcb411a1960cfda3b461e0e32226434fd04bba482bd8e542058a7c",
        "must match `sha256sum corpus/00_smoke/minimal.pptx` exactly"
    );

    let one_title = open(&corpus_deck("one-title.pptx")).expect("one-title opens");
    assert_eq!(
        one_title.input_sha256(),
        "d9a734fdc5fff9f5944657f52fab858b6504aa468aca688dda6ff6c2f4dad89b",
        "must match `sha256sum corpus/00_smoke/one-title.pptx` exactly"
    );
}

/// The rendered field is always 64 lowercase hex characters -- the exact
/// shape Appendix E's `input_sha256` report field expects, and the same
/// canonical-hex convention `ObjectId::to_hex` already uses elsewhere in
/// this codebase.
#[test]
fn fingerprint_is_64_lowercase_hex_chars() {
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let fp = pkg.input_sha256();
    assert_eq!(fp.len(), 64, "expected 64 hex chars, got {fp:?}");
    assert!(
        fp.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "expected lowercase hex only, got {fp:?}"
    );
}

/// D19/SPEC-12 idempotency: opening the identical bytes twice (two
/// independent `Package::open` calls, not a cached/reused `Package`)
/// always yields the same fingerprint.
#[test]
fn fingerprint_is_deterministic_across_independent_opens() {
    let bytes = corpus_deck("minimal.pptx");
    let first = open(&bytes).expect("minimal opens");
    let second = open(&bytes).expect("minimal opens");
    assert_eq!(first.input_sha256(), second.input_sha256());
}

/// Different real files fingerprint differently (the ordinary
/// discriminating case a report envelope relies on to tell inputs apart).
#[test]
fn fingerprint_differs_across_distinct_real_files() {
    let minimal = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let one_title = open(&corpus_deck("one-title.pptx")).expect("one-title opens");
    assert_ne!(minimal.input_sha256(), one_title.input_sha256());
}

/// SPEC-03's own edge-case row says a 60 KB EOCD comment is "ignored for
/// content; not reproduced (container identity not promised)" (IO-INV-4)
/// -- the ZIP/OPC layer deliberately does not treat trailing comment
/// bytes as part of "the package". IO-REQ-23's fingerprint is a different,
/// stricter promise: the *literal input bytes*, not a canonical/reproduced
/// form of them. This appends a few harmless bytes after a real fixture's
/// EOCD record (simulating an EOCD comment; nothing else about the file
/// changes) and checks both halves of that distinction on the same input:
/// `Package::open` still parses it identically (same part count -- the
/// comment truly doesn't affect package content), while the fingerprint
/// still changes (it hashes the bytes actually given to it, comment
/// included) -- catching an implementation that fingerprinted some
/// "canonical" reconstruction instead of the raw input.
#[test]
fn fingerprint_is_sensitive_to_a_trailing_eocd_comment_that_open_itself_ignores() {
    let original = corpus_deck("minimal.pptx");
    let mut with_comment = original.clone();
    // Filler with no accidental "PK\x05\x06" (EOCD signature) substring,
    // short enough to stay inside the 66,560-byte backward-scan bound.
    with_comment.extend_from_slice(b"\x00\x00\x00\x00hello-comment\x00\x00\x00\x00");

    let base = open(&original).expect("original opens");
    let commented = open(&with_comment).expect("original + trailing comment still opens");
    assert_eq!(
        base.parts().len(),
        commented.parts().len(),
        "appending an EOCD comment must not change package content (IO-INV-4)"
    );
    assert_ne!(
        base.input_sha256(),
        commented.input_sha256(),
        "the fingerprint must still change even though package content did not"
    );
}
