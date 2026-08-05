//! xml-rawtree suite (SPEC-02 crate reference: the `RawTree` type; SPEC-03
//! IO-REQ-25 empty-form / namespace / raw-fragment preservation; SEC-REQ-2
//! guard as the enforced front door).
//!
//! Green side: every checked-in 00_smoke part source parses into a RawTree
//! whose spans tile the input exactly (splice identity — the property the
//! dirty-part writer needs, IO-REQ-7/B.47). Red side: hostile inputs die
//! with typed errors BEFORE quick-xml sees them (guard in front), and
//! post-guard breakage quick-xml catches is a typed parse error, never a
//! panic (IO-REQ-15 posture), soaked under seeded mutation like
//! xenon-opc/tests/inflate_read.rs.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_xml::guard::{GuardViolation, XmlLimits};
use xenon_xml::rawtree::{RawKind, RawTree, XmlError};

fn fixture_src_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
}

fn walk_files(dir: &PathBuf, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read fixture-src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            walk_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Reassemble the document from the tree's pieces: start tag + children +
/// end tag for elements, raw span for every leaf. Byte identity with the
/// input proves the span bookkeeping tiles the document with no gap and no
/// overlap — the exact prerequisite of the B.47 anchor-merge writer.
fn splice_node(tree: &RawTree, idx: usize, out: &mut Vec<u8>) {
    let node = tree.node(idx);
    match &node.kind {
        RawKind::Element {
            start_tag,
            end_tag,
            children,
            ..
        } => {
            out.extend_from_slice(tree.bytes(*start_tag));
            for &child in children {
                splice_node(tree, child, out);
            }
            if let Some(end) = end_tag {
                out.extend_from_slice(tree.bytes(*end));
            }
        }
        _ => out.extend_from_slice(tree.bytes(node.span)),
    }
}

fn splice(tree: &RawTree) -> Vec<u8> {
    let mut out = Vec::new();
    for &idx in tree.top_level() {
        splice_node(tree, idx, &mut out);
    }
    out
}

/// Strict tiling: inside every non-empty element, children cover exactly
/// [start_tag.end, end_tag.start) back to back; top level covers the whole
/// input.
fn assert_tiling(tree: &RawTree, idx: usize, label: &str) {
    let node = tree.node(idx);
    if let RawKind::Element {
        start_tag,
        end_tag,
        children,
        empty_form,
        ..
    } = &node.kind
    {
        assert_eq!(
            node.span.start, start_tag.start,
            "{label}: span vs start tag"
        );
        if *empty_form {
            assert!(end_tag.is_none(), "{label}: empty form has no end tag");
            assert!(children.is_empty(), "{label}: empty form has no children");
            assert_eq!(node.span.end, start_tag.end, "{label}: empty form span");
            return;
        }
        let end = end_tag.unwrap_or_else(|| panic!("{label}: non-empty element without end tag"));
        let mut cursor = start_tag.end;
        for &child in children {
            let c = tree.node(child);
            assert_eq!(c.span.start, cursor, "{label}: gap/overlap before child");
            cursor = c.span.end;
            assert_tiling(tree, child, label);
        }
        assert_eq!(cursor, end.start, "{label}: gap before end tag");
        assert_eq!(node.span.end, end.end, "{label}: span vs end tag");
    }
}

#[test]
fn every_00_smoke_part_source_splices_byte_identical() {
    let mut files = Vec::new();
    walk_files(&fixture_src_root(), &mut files);
    assert!(
        files.len() >= 48,
        "expected the 00_smoke part sources, found {}",
        files.len()
    );
    let limits = XmlLimits::default();
    for f in files {
        let bytes = fs::read(&f).expect("read part source");
        let tree = RawTree::parse(&bytes, &limits)
            .unwrap_or_else(|e| panic!("parse {}: {e:?}", f.display()));
        assert_eq!(
            splice(&tree),
            bytes,
            "{}: splice must reproduce the input byte-for-byte",
            f.display()
        );
        let mut cursor = 0usize;
        for &idx in tree.top_level() {
            let node = tree.node(idx);
            assert_eq!(cursor, node.span.start, "{}: top-level gap", f.display());
            cursor = node.span.end;
        }
        assert_eq!(cursor, bytes.len(), "{}: trailing gap", f.display());
        assert_tiling(&tree, tree.root_index(), &f.display().to_string());
    }
}

#[test]
fn empty_element_form_is_preserved_as_read() {
    // IO-REQ-25: expand_empty_elements=false — <a/> vs <a></a> must survive.
    let doc = b"<r><a/><b></b></r>";
    let tree = RawTree::parse(doc, &XmlLimits::default()).expect("well-formed");
    let root = tree.node(tree.root_index());
    let RawKind::Element { children, .. } = &root.kind else {
        panic!("root is an element");
    };
    let [a, b] = children[..] else {
        panic!("two children, got {}", children.len());
    };
    match &tree.node(a).kind {
        RawKind::Element {
            empty_form,
            end_tag,
            ..
        } => {
            assert!(*empty_form, "<a/> reads back as empty form");
            assert!(end_tag.is_none());
        }
        k => panic!("child a: {k:?}"),
    }
    match &tree.node(b).kind {
        RawKind::Element {
            empty_form,
            end_tag,
            ..
        } => {
            assert!(!*empty_form, "<b></b> must NOT collapse to <b/>");
            assert_eq!(tree.bytes(end_tag.expect("end tag")), b"</b>");
        }
        k => panic!("child b: {k:?}"),
    }
    assert_eq!(splice(&tree), doc);
}

#[test]
fn fixture_empty_forms_survive() {
    // The minimal slide carries <p:grpSpPr/> and friends; the flag must be
    // set for them (the DOM-normalization trap IO-REQ-25 names).
    let path = fixture_src_root()
        .join("minimal")
        .join("ppt")
        .join("slides")
        .join("slide1.xml");
    let bytes = fs::read(&path).expect("read slide1.xml");
    let tree = RawTree::parse(&bytes, &XmlLimits::default()).expect("fixture parses");
    let mut empties = Vec::new();
    for idx in 0..tree.len() {
        if let RawKind::Element {
            name, empty_form, ..
        } = &tree.node(idx).kind
        {
            if *empty_form {
                empties.push(String::from_utf8_lossy(name).into_owned());
            }
        }
    }
    for expected in [
        "p:cNvPr",
        "p:cNvGrpSpPr",
        "p:nvPr",
        "p:grpSpPr",
        "a:masterClrMapping",
    ] {
        assert!(
            empties.iter().any(|n| n == expected),
            "expected empty-form {expected}, saw {empties:?}"
        );
    }
}

#[test]
fn root_xmlns_declarations_captured_verbatim_in_order() {
    // IO-REQ-25: "root namespace declarations captured verbatim".
    let path = fixture_src_root()
        .join("minimal")
        .join("ppt")
        .join("slides")
        .join("slide1.xml");
    let bytes = fs::read(&path).expect("read slide1.xml");
    let tree = RawTree::parse(&bytes, &XmlLimits::default()).expect("fixture parses");
    let decls: Vec<(&[u8], &[u8])> = tree
        .root_ns_decls()
        .iter()
        .map(|a| (a.name.as_slice(), a.value_raw.as_slice()))
        .collect();
    assert_eq!(
        decls,
        vec![
            (
                b"xmlns:a".as_slice(),
                b"http://schemas.openxmlformats.org/drawingml/2006/main".as_slice()
            ),
            (
                b"xmlns:r".as_slice(),
                b"http://schemas.openxmlformats.org/officeDocument/2006/relationships".as_slice()
            ),
            (
                b"xmlns:p".as_slice(),
                b"http://schemas.openxmlformats.org/presentationml/2006/main".as_slice()
            ),
        ],
        "declaration order and bytes must be exactly as authored"
    );
}

#[test]
fn attribute_order_and_raw_values_preserved() {
    // Attr order preserved; values stay RAW (escaped as authored) — nothing
    // is expanded at this layer (SEC-REQ-2 posture continues into storage).
    let doc = br#"<x b="2" a="1" v="&amp;&#65;"/>"#;
    let tree = RawTree::parse(doc, &XmlLimits::default()).expect("well-formed");
    let RawKind::Element { attrs, .. } = &tree.node(tree.root_index()).kind else {
        panic!("root is an element");
    };
    let got: Vec<(&[u8], &[u8])> = attrs
        .iter()
        .map(|a| (a.name.as_slice(), a.value_raw.as_slice()))
        .collect();
    assert_eq!(
        got,
        vec![
            (b"b".as_slice(), b"2".as_slice()),
            (b"a".as_slice(), b"1".as_slice()),
            (b"v".as_slice(), b"&amp;&#65;".as_slice()),
        ]
    );
}

#[test]
fn references_are_kept_verbatim_never_expanded() {
    let doc = b"<p>x&#65;y&amp;z</p>";
    let tree = RawTree::parse(doc, &XmlLimits::default()).expect("well-formed");
    let RawKind::Element { children, .. } = &tree.node(tree.root_index()).kind else {
        panic!("root is an element");
    };
    let kinds: Vec<&RawKind> = children.iter().map(|&c| &tree.node(c).kind).collect();
    assert!(
        matches!(
            kinds[..],
            [
                RawKind::Text,
                RawKind::Ref,
                RawKind::Text,
                RawKind::Ref,
                RawKind::Text
            ]
        ),
        "expected text/ref alternation, got {kinds:?}"
    );
    // The ref spans carry the un-expanded source bytes.
    assert_eq!(tree.bytes(tree.node(children[1]).span), b"&#65;");
    assert_eq!(tree.bytes(tree.node(children[3]).span), b"&amp;");
    assert_eq!(splice(&tree), doc);
}

#[test]
fn comment_cdata_pi_and_decl_spans_are_verbatim() {
    let doc = b"<?xml version=\"1.0\"?><r><!-- c --><![CDATA[<&raw>]]><?target data?></r>";
    let tree = RawTree::parse(doc, &XmlLimits::default()).expect("well-formed");
    assert!(matches!(tree.node(tree.top_level()[0]).kind, RawKind::Decl));
    let RawKind::Element { children, .. } = &tree.node(tree.root_index()).kind else {
        panic!("root is an element");
    };
    assert_eq!(tree.bytes(tree.node(children[0]).span), b"<!-- c -->");
    assert!(matches!(tree.node(children[0]).kind, RawKind::Comment));
    assert_eq!(
        tree.bytes(tree.node(children[1]).span),
        b"<![CDATA[<&raw>]]>"
    );
    assert!(matches!(tree.node(children[1]).kind, RawKind::CData));
    assert_eq!(tree.bytes(tree.node(children[2]).span), b"<?target data?>");
    assert!(matches!(tree.node(children[2]).kind, RawKind::Pi));
    assert_eq!(splice(&tree), doc);
}

#[test]
fn leading_utf8_bom_is_stripped_before_parsing() {
    // XML 1.0 Appendix F: a leading UTF-8 BOM is a valid encoding signature,
    // not document content. Real-world files carry one (e.g. Apache POI's
    // own bug60499 fixture) directly before the `<?xml` declaration.
    let doc: &[u8] = b"<?xml version=\"1.0\"?><r><a/></r>";
    let mut bom_doc = vec![0xEF, 0xBB, 0xBF];
    bom_doc.extend_from_slice(doc);

    let tree = RawTree::parse(&bom_doc, &XmlLimits::default())
        .expect("leading BOM must not be treated as text outside the root element");

    // The strip must happen once, up front -- every span (guard scan,
    // quick-xml offsets, `src`) has to agree on the same de-BOM'd bytes, or
    // splicing would silently reintroduce (or misalign around) the BOM.
    assert!(!tree.src().starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(splice(&tree), doc);
}

#[test]
fn guard_is_the_enforced_front_door() {
    // SEC-REQ-2: hostile constructs die at the guard with the SAME typed
    // violations the guard suite pins — quick-xml never sees these bytes.
    let limits = XmlLimits::default();

    let doctype = br#"<?xml version="1.0"?><!DOCTYPE p [ <!ENTITY a "b"> ]><p/>"#;
    assert!(matches!(
        RawTree::parse(doctype, &limits),
        Err(XmlError::Guard(GuardViolation::DtdForbidden { .. }))
    ));

    let laughs = br#"<!DOCTYPE lolz [<!ENTITY lol "lol">]><lolz>&lol;</lolz>"#;
    assert!(matches!(
        RawTree::parse(laughs, &limits),
        Err(XmlError::Guard(GuardViolation::DtdForbidden { .. }))
    ));

    assert!(matches!(
        RawTree::parse(b"<p>&xxe;</p>", &limits),
        Err(XmlError::Guard(GuardViolation::EntityForbidden { .. }))
    ));

    let mut deep = Vec::new();
    for _ in 0..257 {
        deep.extend_from_slice(b"<a>");
    }
    for _ in 0..257 {
        deep.extend_from_slice(b"</a>");
    }
    assert!(matches!(
        RawTree::parse(&deep, &limits),
        Err(XmlError::Guard(GuardViolation::DepthCeiling { .. }))
    ));
}

#[test]
fn node_ceiling_applies_to_materialized_nodes_too() {
    // DM-REQ-19 defense in depth: quick-xml splits text at references, so
    // the materialized count can exceed the guard's run-level count — the
    // ceiling still binds on what is actually stored.
    let limits = XmlLimits {
        max_nodes: 3,
        ..XmlLimits::default()
    };
    // Guard count: root + 1 text run = 2 <= 3. Materialized: root + 5 = 6.
    assert!(matches!(
        RawTree::parse(b"<p>x&amp;y&amp;z</p>", &limits),
        Err(XmlError::Guard(GuardViolation::NodeCeiling { .. }))
    ));
}

#[test]
fn post_guard_breakage_is_a_typed_parse_error() {
    // The guard scopes end-tag NAME matching to the real parser (documented
    // in guard.rs); quick-xml must catch it and surface as XmlError::Parse.
    let limits = XmlLimits::default();
    match RawTree::parse(b"<a></b>", &limits) {
        Err(XmlError::Parse { .. }) => {}
        other => panic!("mismatched end tag must be a typed parse error, got {other:?}"),
    }
    // Duplicate attributes pass the guard (not its job) but not the parser.
    match RawTree::parse(br#"<a x="1" x="2"/>"#, &limits) {
        Err(XmlError::Parse { .. }) => {}
        other => panic!("duplicate attribute must be a typed parse error, got {other:?}"),
    }
}

/// xorshift64* — same deterministic PRNG as inflate_read.rs's soak.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

#[test]
fn mutation_soak_never_panics_and_ok_results_still_splice() {
    // REL-REQ-5 stand-in mirroring inflate_read.rs: seeded single-byte
    // mutations of a real part source; every outcome is Ok or a typed
    // XmlError — and anything accepted must still satisfy splice identity
    // (a mutated doc that parses is a valid doc whose spans must tile).
    let path = fixture_src_root()
        .join("minimal")
        .join("ppt")
        .join("theme")
        .join("theme1.xml");
    let base = fs::read(&path).expect("read theme1.xml");
    let limits = XmlLimits::default();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut accepted = 0u32;
    for _ in 0..512 {
        let mut mutated = base.clone();
        let pos = (rng.next() as usize) % mutated.len();
        let val = (rng.next() & 0xFF) as u8;
        mutated[pos] = val;
        if let Ok(tree) = RawTree::parse(&mutated, &limits) {
            accepted += 1;
            assert_eq!(
                splice(&tree),
                mutated,
                "accepted mutant at byte {pos} must still splice identically"
            );
        }
    }
    // Sanity: the soak exercises both sides (some mutants stay well-formed,
    // e.g. flips inside text/attribute values; many break the markup).
    assert!(accepted > 0, "soak never accepted a mutant");
    assert!(accepted < 512, "soak never rejected a mutant");
}
