//! SEC-REQ-2 hardening suite (xml-hardening per the SPEC-02 CI touch map).
//!
//! Green side: every checked-in 00_smoke part source (the same bytes zipped
//! into corpus/00_smoke by tools/build_smoke_fixtures.ps1) passes the guard.
//! Red side: DTD machinery, non-built-in entities, and each SEC-REQ-2
//! ceiling, at its boundary where cheap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_xml::guard::{guard_scan, GuardViolation, XmlLimits};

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

#[test]
fn accepts_every_00_smoke_part_source() {
    let mut files = Vec::new();
    walk_files(&fixture_src_root(), &mut files);
    assert!(
        files.len() >= 4,
        "expected the 00_smoke part sources to be present"
    );
    let limits = XmlLimits::default();
    for f in files {
        let bytes = fs::read(&f).expect("read part source");
        let report = guard_scan(&bytes, &limits)
            .unwrap_or_else(|v| panic!("guard rejected {}: {v:?}", f.display()));
        assert!(report.nodes > 0, "no nodes counted in {}", f.display());
    }
}

#[test]
fn rejects_doctype_prolog() {
    let doc = br#"<?xml version="1.0"?><!DOCTYPE p [ <!ENTITY a "b"> ]><p/>"#;
    assert!(matches!(
        guard_scan(doc, &XmlLimits::default()),
        Err(GuardViolation::DtdForbidden { .. })
    ));
}

#[test]
fn rejects_billion_laughs_at_the_doctype() {
    let doc = br#"<?xml version="1.0"?>
<!DOCTYPE lolz [
  <!ENTITY lol "lol">
  <!ENTITY lol2 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;">
  <!ENTITY lol3 "&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;">
]>
<lolz>&lol3;</lolz>"#;
    assert!(matches!(
        guard_scan(doc, &XmlLimits::default()),
        Err(GuardViolation::DtdForbidden { .. })
    ));
}

#[test]
fn rejects_bare_entity_declaration() {
    assert!(matches!(
        guard_scan(br#"<!ENTITY x "y"><p/>"#, &XmlLimits::default()),
        Err(GuardViolation::DtdForbidden { .. })
    ));
}

#[test]
fn rejects_non_builtin_entity_in_text_and_attribute() {
    assert!(matches!(
        guard_scan(b"<p>&xxe;</p>", &XmlLimits::default()),
        Err(GuardViolation::EntityForbidden { .. })
    ));
    assert!(matches!(
        guard_scan(br#"<p a="&xxe;"/>"#, &XmlLimits::default()),
        Err(GuardViolation::EntityForbidden { .. })
    ));
}

#[test]
fn accepts_builtins_and_char_refs() {
    let doc = "<p a=\"&amp;&lt;&gt;&apos;&quot;\">x&#65;&#x1F600;y</p>".as_bytes();
    let report = guard_scan(doc, &XmlLimits::default()).expect("built-ins are legal");
    // element + one text run (refs are part of the run)
    assert_eq!(report.nodes, 2);
}

#[test]
fn rejects_invalid_char_refs() {
    for doc in [
        b"<p>&#x110000;</p>".as_slice(), // beyond U+10FFFF
        b"<p>&#xD800;</p>".as_slice(),   // surrogate
        b"<p>&#0;</p>".as_slice(),       // NUL
        b"<p>&#;</p>".as_slice(),        // no digits
    ] {
        assert!(
            matches!(
                guard_scan(doc, &XmlLimits::default()),
                Err(GuardViolation::BadCharRef { .. })
            ),
            "accepted: {}",
            String::from_utf8_lossy(doc)
        );
    }
}

fn nested(depth: usize) -> Vec<u8> {
    let mut doc = Vec::new();
    for _ in 0..depth {
        doc.extend_from_slice(b"<a>");
    }
    for _ in 0..depth {
        doc.extend_from_slice(b"</a>");
    }
    doc
}

#[test]
fn depth_ceiling_boundary_256() {
    let limits = XmlLimits::default();
    let ok = guard_scan(&nested(256), &limits).expect("depth 256 is within the ceiling");
    assert_eq!(ok.max_depth_seen, 256);
    assert!(matches!(
        guard_scan(&nested(257), &limits),
        Err(GuardViolation::DepthCeiling { .. })
    ));
}

fn many_attrs(n: usize) -> Vec<u8> {
    let mut doc = Vec::from(&b"<p"[..]);
    for k in 0..n {
        doc.extend_from_slice(format!(" a{k}=\"v\"").as_bytes());
    }
    doc.extend_from_slice(b"/>");
    doc
}

#[test]
fn attr_count_ceiling_boundary_1024() {
    let limits = XmlLimits::default();
    assert!(guard_scan(&many_attrs(1024), &limits).is_ok());
    assert!(matches!(
        guard_scan(&many_attrs(1025), &limits),
        Err(GuardViolation::AttrCountCeiling { .. })
    ));
}

#[test]
fn name_and_value_length_ceilings_1_mib() {
    let limits = XmlLimits::default();

    let mut ok_name = Vec::from(&b"<"[..]);
    ok_name.extend(std::iter::repeat_n(b'a', 1 << 20));
    ok_name.extend_from_slice(b"/>");
    assert!(guard_scan(&ok_name, &limits).is_ok());

    let mut long_name = Vec::from(&b"<"[..]);
    long_name.extend(std::iter::repeat_n(b'a', (1 << 20) + 1));
    long_name.extend_from_slice(b"/>");
    assert!(matches!(
        guard_scan(&long_name, &limits),
        Err(GuardViolation::NameLenCeiling { .. })
    ));

    let mut long_value = Vec::from(&br#"<p a=""#[..]);
    long_value.extend(std::iter::repeat_n(b'v', (1 << 20) + 1));
    long_value.extend_from_slice(b"\"/>");
    assert!(matches!(
        guard_scan(&long_value, &limits),
        Err(GuardViolation::ValueLenCeiling { .. })
    ));
}

#[test]
fn node_ceiling_is_configurable_and_defaults_to_2_pow_22() {
    assert_eq!(XmlLimits::default().max_nodes, 1 << 22); // DM-REQ-19
    let limits = XmlLimits {
        max_nodes: 4,
        ..XmlLimits::default()
    };
    // root + 4 children = 5 nodes > 4
    assert!(matches!(
        guard_scan(b"<r><a/><a/><a/><a/></r>", &limits),
        Err(GuardViolation::NodeCeiling { .. })
    ));
    let limits = XmlLimits {
        max_nodes: 5,
        ..XmlLimits::default()
    };
    assert!(guard_scan(b"<r><a/><a/><a/><a/></r>", &limits).is_ok());
}

#[test]
fn rejects_structural_breakage() {
    let cases: [(&[u8], &str); 7] = [
        (b"x<p/>", "text before root"),
        (b"<p>", "unclosed element"),
        (b"</p>", "end tag without start"),
        (b"<p/><q/>", "second root"),
        (b"<", "lone '<'"),
        (br#"<p a="<"/>"#, "'<' in attribute value"),
        (b"", "empty input"),
    ];
    for (doc, label) in cases {
        assert!(
            matches!(
                guard_scan(doc, &XmlLimits::default()),
                Err(GuardViolation::Malformed { .. })
            ),
            "guard accepted {label}"
        );
    }
}

#[test]
fn comments_pis_and_cdata_pass_and_count() {
    let doc = b"<?xml version=\"1.0\"?><!-- c --><r><![CDATA[<&junk>]]></r>";
    let report = guard_scan(doc, &XmlLimits::default()).expect("legal constructs");
    // PI + comment + element + CDATA
    assert_eq!(report.nodes, 4);
    // ...but CDATA cannot appear outside the root
    assert!(matches!(
        guard_scan(b"<![CDATA[x]]><r/>", &XmlLimits::default()),
        Err(GuardViolation::Malformed { .. })
    ));
}
