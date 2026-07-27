//! IO-A1 relationship-graph suite (SPEC-03 §4.1 + the expanded rel edge
//! table): edge list in file order per rels part; duplicate `Id` keeps
//! both edges with a `duplicate-rel-id` diagnostic and first-wins
//! navigation; internal targets classified resolvable / dangling /
//! self-loop / cross-part cycle (cycles are data, not errors); exactly one
//! package-level officeDocument edge (zero fatal, multiple first-wins with
//! an `invalid-structure` warning); external targets recorded verbatim and
//! never dereferenced (SEC-REQ-4).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::package::{Package, PackageError};
use xenon_model::rels::{RelMode, TargetClass, PACKAGE_SOURCE};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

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

/// Stored-only ZIP builder (same shape as package_read.rs).
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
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

const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Rels-part XML from (id, type, target, external?) rows, file order.
fn rels_xml(rows: &[(&str, &str, &str, bool)]) -> Vec<u8> {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{REL_NS}\">\n"
    );
    for (id, ty, target, external) in rows {
        s.push_str(&format!(
            "  <Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{target}\""
        ));
        if *external {
            s.push_str(" TargetMode=\"External\"");
        }
        s.push_str("/>\n");
    }
    s.push_str("</Relationships>");
    s.into_bytes()
}

/// Package with the given package-level rels rows plus extra members.
fn pkg_with(pkg_rels_rows: &[(&str, &str, &str, bool)], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let pkg_rels = rels_xml(pkg_rels_rows);
    let mut members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", &pkg_rels),
        ("ppt/presentation.xml", b"<x/>"),
    ];
    members.extend_from_slice(extra);
    build_zip(&members)
}

fn od_rows() -> Vec<(&'static str, &'static str, &'static str, bool)> {
    vec![("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false)]
}

// ---------------------------------------------------------------- corpus

#[test]
fn minimal_office_document_edge_resolves() {
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let od = pkg.rel_graph().office_document().expect("od edge");
    assert_eq!(od.source, PACKAGE_SOURCE);
    assert_eq!(od.id, "rId1");
    assert_eq!(od.mode, RelMode::Internal);
    assert_eq!(od.navigable_target(), Some("/ppt/presentation.xml"));
    assert_eq!(od.class, TargetClass::Resolvable);
}

#[test]
fn relative_targets_resolve_against_the_source_base() {
    // slide1's rels use "../slideLayouts/slideLayout1.xml" — dot-segment
    // resolution against the source part's base directory.
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let edge = pkg
        .rel_graph()
        .edge("/ppt/slides/slide1.xml", "rId1")
        .expect("slide rel");
    assert_eq!(
        edge.navigable_target(),
        Some("/ppt/slideLayouts/slideLayout1.xml")
    );
    // The raw target string is preserved verbatim.
    assert_eq!(edge.target_raw, "../slideLayouts/slideLayout1.xml");
}

#[test]
fn edges_keep_file_order_per_rels_part() {
    // IO-A1 step 1: edge list preserves file order per rels part (INV-4).
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let ids: Vec<&str> = pkg
        .rel_graph()
        .edges_from("/ppt/presentation.xml")
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, vec!["rId1", "rId2"]);
}

#[test]
fn minimal_master_layout_pair_is_a_recorded_cycle_no_diagnostic() {
    // slideMaster1 -> slideLayout1 and slideLayout1 -> slideMaster1: a real
    // cross-part cycle in the smallest valid deck. IO-A1 step 3 + edge
    // table: "cycles are data, not errors — recorded, no diagnostic".
    let pkg = open(&corpus_deck("minimal.pptx")).expect("minimal opens");
    let cycle_edges: Vec<(&str, &str)> = pkg
        .rel_graph()
        .edges()
        .iter()
        .filter(|e| e.class == TargetClass::CycleMember)
        .map(|e| (e.source.as_str(), e.id.as_str()))
        .collect();
    assert_eq!(
        cycle_edges,
        vec![
            ("/ppt/slideLayouts/slideLayout1.xml", "rId1"),
            ("/ppt/slideMasters/slideMaster1.xml", "rId1"),
        ]
    );
    // Cycle members stay navigable (demand-driven navigation, visited set).
    for e in pkg.rel_graph().edges() {
        if e.class == TargetClass::CycleMember {
            assert!(e.navigable_target().is_some());
        }
    }
    assert!(
        pkg.diagnostics().is_empty(),
        "cycles emit no diagnostic; got {:?}",
        pkg.diagnostics()
    );
}

// ----------------------------------------------------------- tie-breaks

#[test]
fn duplicate_rel_id_keeps_both_edges_first_wins_navigation() {
    // IO-A1 step 2: keep both, diagnose duplicate-rel-id, resolve to the
    // first (documented tie-break).
    let zip = pkg_with(
        &[
            ("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false),
            ("rId9", "http://example.com/rel", "a.xml", false),
            ("rId9", "http://example.com/rel", "b.xml", false),
        ],
        &[("a.xml", b"<a/>"), ("b.xml", b"<b/>")],
    );
    let pkg = open(&zip).expect("package opens");
    let dupes: Vec<&str> = pkg
        .rel_graph()
        .edges_from(PACKAGE_SOURCE)
        .iter()
        .filter(|e| e.id == "rId9")
        .map(|e| e.target_raw.as_str())
        .collect();
    assert_eq!(dupes, vec!["a.xml", "b.xml"], "both edges preserved");
    let nav = pkg.rel_graph().edge(PACKAGE_SOURCE, "rId9").expect("edge");
    assert_eq!(nav.target_raw, "a.xml", "first occurrence wins navigation");
    assert!(pkg.diagnostics().iter().any(|d| matches!(
        d,
        Diagnostic::DuplicateRelId { source, id } if source == PACKAGE_SOURCE && id == "rId9"
    )));
}

// ------------------------------------------------------- classification

#[test]
fn dangling_target_is_classified_with_broken_reference_diagnostic() {
    // Edge table: "Rel to absent part: navigational nil; broken-reference
    // diagnostic; rel round-trips" (IO-REQ-3).
    let zip = pkg_with(
        &[
            ("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false),
            ("rId2", "http://example.com/rel", "missing/part.xml", false),
        ],
        &[],
    );
    let pkg = open(&zip).expect("package opens");
    let edge = pkg.rel_graph().edge(PACKAGE_SOURCE, "rId2").expect("edge");
    assert_eq!(edge.class, TargetClass::Dangling);
    assert_eq!(edge.navigable_target(), None, "navigational nil");
    assert_eq!(edge.target_raw, "missing/part.xml", "preserved verbatim");
    assert!(pkg.diagnostics().iter().any(|d| matches!(
        d,
        Diagnostic::BrokenReference { source, id, .. }
            if source == PACKAGE_SOURCE && id == "rId2"
    )));
}

#[test]
fn self_referential_rel_is_navigational_nil_with_diagnostic() {
    // Edge table: "Self-referential rel: navigational nil + diagnostic;
    // preserved" (IO-A1).
    let rels = rels_xml(&[("rId1", "http://example.com/rel", "a.xml", false)]);
    let zip = pkg_with(
        &od_rows(),
        &[("a.xml", b"<a/>"), ("_rels/a.xml.rels", &rels)],
    );
    let pkg = open(&zip).expect("package opens");
    let edge = pkg.rel_graph().edge("/a.xml", "rId1").expect("edge");
    assert_eq!(edge.class, TargetClass::SelfLoop);
    assert_eq!(edge.navigable_target(), None, "navigational nil");
    assert!(pkg.diagnostics().iter().any(|d| matches!(
        d,
        Diagnostic::SelfReference { source, id } if source == "/a.xml" && id == "rId1"
    )));
}

#[test]
fn synthetic_cross_part_cycle_recorded_without_diagnostic() {
    let a_rels = rels_xml(&[("rId1", "http://example.com/rel", "b.xml", false)]);
    let b_rels = rels_xml(&[("rId1", "http://example.com/rel", "a.xml", false)]);
    let zip = pkg_with(
        &od_rows(),
        &[
            ("a.xml", b"<a/>"),
            ("b.xml", b"<b/>"),
            ("_rels/a.xml.rels", &a_rels),
            ("_rels/b.xml.rels", &b_rels),
        ],
    );
    let pkg = open(&zip).expect("package opens");
    for (source, target) in [("/a.xml", "/b.xml"), ("/b.xml", "/a.xml")] {
        let edge = pkg.rel_graph().edge(source, "rId1").expect("edge");
        assert_eq!(edge.class, TargetClass::CycleMember);
        assert_eq!(edge.navigable_target(), Some(target));
    }
    assert!(
        pkg.diagnostics().is_empty(),
        "cycles are data, not errors; got {:?}",
        pkg.diagnostics()
    );
}

#[test]
fn external_target_recorded_verbatim_never_resolved() {
    // IO-A1 step 5 / SEC-REQ-4: record URI verbatim; never dereference.
    let zip = pkg_with(
        &[
            ("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false),
            (
                "rId2",
                "http://example.com/rel",
                "http://example.com/x?q=1#f",
                true,
            ),
        ],
        &[],
    );
    let pkg = open(&zip).expect("package opens");
    let edge = pkg.rel_graph().edge(PACKAGE_SOURCE, "rId2").expect("edge");
    assert_eq!(edge.mode, RelMode::External);
    assert_eq!(edge.class, TargetClass::External);
    assert_eq!(edge.target_raw, "http://example.com/x?q=1#f");
    assert_eq!(edge.navigable_target(), None);
    assert!(
        pkg.diagnostics().is_empty(),
        "external mode is not an anomaly; got {:?}",
        pkg.diagnostics()
    );
}

#[test]
fn fragment_and_query_kept_verbatim_navigation_uses_the_prefix() {
    // Expanded rel table: "target string preserved verbatim; navigation
    // uses the part-name prefix only" (IO-REQ-12 posture).
    let zip = pkg_with(
        &[
            ("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false),
            ("rId2", "http://example.com/rel", "a.xml#frag", false),
        ],
        &[("a.xml", b"<a/>")],
    );
    let pkg = open(&zip).expect("package opens");
    let edge = pkg.rel_graph().edge(PACKAGE_SOURCE, "rId2").expect("edge");
    assert_eq!(edge.target_raw, "a.xml#frag");
    assert_eq!(edge.navigable_target(), Some("/a.xml"));
    assert_eq!(edge.class, TargetClass::Resolvable);
}

// ---------------------------------------------------- officeDocument gate

#[test]
fn zero_office_document_edges_is_fatal() {
    // IO-A1 step 4: zero => fatal E_MALFORMED_REQUIRED.
    let zip = pkg_with(
        &[(
            "rId1",
            "http://example.com/rel",
            "ppt/presentation.xml",
            false,
        )],
        &[],
    );
    assert!(matches!(
        open(&zip),
        Err(PackageError::MalformedRequired { .. })
    ));
}

#[test]
fn multiple_office_document_edges_first_wins_with_warning() {
    // IO-A1 step 4: multiple => first in file order + invalid-structure.
    let zip = pkg_with(
        &[
            ("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false),
            ("rId2", OFFICE_DOCUMENT, "other.xml", false),
        ],
        &[("other.xml", b"<o/>")],
    );
    let pkg = open(&zip).expect("package opens");
    let od = pkg.rel_graph().office_document().expect("od edge");
    assert_eq!(od.id, "rId1", "first in file order wins");
    assert!(pkg
        .diagnostics()
        .iter()
        .any(|d| matches!(d, Diagnostic::InvalidStructure { .. })));
}

#[test]
fn office_document_target_missing_is_fatal() {
    // SPEC-03 fatal class "missing presentation.xml": the officeDocument
    // edge exists but its target part does not.
    let zip = build_zip(&[
        ("[Content_Types].xml", CT_XML),
        (
            "_rels/.rels",
            &rels_xml(&[("rId1", OFFICE_DOCUMENT, "ppt/presentation.xml", false)]),
        ),
    ]);
    assert!(matches!(
        open(&zip),
        Err(PackageError::MalformedRequired { .. })
    ));
}

// ------------------------------------------------------------ recoverable

#[test]
fn malformed_per_part_rels_is_recoverable_with_diagnostic() {
    // SPEC-03 error classes: malformed part => retain bytes, skip, diagnose,
    // continue (IO-REQ-15 posture — never a fatal, never a panic).
    let zip = pkg_with(
        &od_rows(),
        &[
            ("a.xml", b"<a/>"),
            ("_rels/a.xml.rels", b"<Relationships><broken"),
        ],
    );
    let pkg = open(&zip).expect("package still opens");
    assert!(pkg.rel_graph().edges_from("/a.xml").is_empty());
    assert!(pkg.diagnostics().iter().any(|d| matches!(
        d,
        Diagnostic::MalformedPart { name, .. } if name == "/_rels/a.xml.rels"
    )));
    // The broken rels part's bytes are retained for round-trip.
    assert!(pkg.part("/_rels/a.xml.rels").is_some());
}
