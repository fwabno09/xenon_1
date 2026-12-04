//! `add_slide{layout, near}` on a deck with more than one master: which
//! master the new slide's layout belongs to.
//!
//! A master is a design. The rule under test is that a slide added beside
//! another is of that slide's design: its layout is found among that
//! master's own, or built there -- and not borrowed from a different
//! master that happens to have one of the kind. The one exception is a
//! master with no title and body of its own, which has no design for a
//! layout to take after; a slide added beside one of its slides may use
//! another master's layout.
//!
//! No checked-in deck has three masters of the three sorts this needs, so
//! the deck is put together here from hand-written parts (and a real
//! theme, taken from a corpus deck).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_core::engine::{Blob, Engine};
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument";
const EMPTY_TREE: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const CLR_MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;

/// A stored (uncompressed) ZIP of `members`: the hand-built package
/// pattern this crate's other synthetic tests use.
fn build_zip(members: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        let name_len = u16::try_from(name.len()).expect("short name");
        let crc = crc32(data);
        out.extend_from_slice(b"PK\x03\x04");
        for field in [20u16, 0, 0, 0, 0x0021] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        for field in [crc, size, size] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        for field in [20u16, 20, 0, 0, 0, 0x0021] {
            cd.extend_from_slice(&field.to_le_bytes());
        }
        for field in [crc, size, size] {
            cd.extend_from_slice(&field.to_le_bytes());
        }
        cd.extend_from_slice(&name_len.to_le_bytes());
        for field in [0u16, 0, 0, 0] {
            cd.extend_from_slice(&field.to_le_bytes());
        }
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(members.len()).expect("few members");
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    for field in [0u16, 0, count, count] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// The CRC-32 a ZIP member carries (the reflected 0xEDB88320 one).
fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn xml(body: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{body}"#).into_bytes()
}

fn rels(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    let rows: String = rows
        .iter()
        .map(|(id, kind, target)| {
            format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
        })
        .collect();
    xml(&format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rows}</Relationships>"#
    ))
}

/// One placeholder, with a box of its own when `x` is given.
fn placeholder(id: u32, ph: &str, x: Option<i64>) -> String {
    let frame = x.map_or_else(
        || "<p:spPr/>".to_string(),
        |x| {
            format!(
                r#"<p:spPr><a:xfrm><a:off x="{x}" y="{}"/><a:ext cx="8000000" cy="1000000"/></a:xfrm></p:spPr>"#,
                i64::from(id) * 600_000
            )
        },
    );
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Box {id}"/><p:cNvSpPr/><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr>{frame}<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#
    )
}

/// A master whose title and body (when it has them) start at `x`, listing
/// one layout under `layout_id`.
fn master(x: Option<i64>, layout_id: u64) -> Vec<u8> {
    let boxes = x.map_or_else(String::new, |x| {
        placeholder(2, r#"type="title""#, Some(x))
            + &placeholder(3, r#"type="body" idx="1""#, Some(x))
    });
    xml(&format!(
        r#"<p:sldMaster {NS}><p:cSld><p:spTree>{EMPTY_TREE}{boxes}</p:spTree></p:cSld>{CLR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id="{layout_id}" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
    ))
}

fn layout(kind: Option<&str>, boxes: &str) -> Vec<u8> {
    let kind = kind.map_or_else(String::new, |k| format!(r#" type="{k}""#));
    xml(&format!(
        r#"<p:sldLayout {NS}{kind}><p:cSld name="L"><p:spTree>{EMPTY_TREE}{boxes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
    ))
}

/// The theme of a corpus deck: a real one, for the masters to share.
fn corpus_theme() -> Vec<u8> {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join("three-slides.pptx");
    let donor = fs::read(&corpus).expect("the corpus deck the theme is taken from");
    let donor = Package::open(&donor, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    donor
        .parts()
        .iter()
        .find(|p| p.name().starts_with("/ppt/theme/"))
        .expect("the corpus deck has a theme")
        .bytes()
        .to_vec()
}

/// Master `n` and what hangs off it: its one layout, the one slide on that
/// layout, its theme, and the rels that tie them together.
fn family(n: usize, master: Vec<u8>, layout: Vec<u8>, theme: &[u8]) -> Vec<(String, Vec<u8>)> {
    let layout_target = format!("../slideLayouts/slideLayout{n}.xml");
    let slide = xml(&format!(
        r#"<p:sld {NS}><p:cSld><p:spTree>{EMPTY_TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    ));
    vec![
        (format!("ppt/slideMasters/slideMaster{n}.xml"), master),
        (
            format!("ppt/slideMasters/_rels/slideMaster{n}.xml.rels"),
            rels(&[
                ("rId1", "slideLayout", &layout_target),
                ("rId2", "theme", &format!("../theme/theme{n}.xml")),
            ]),
        ),
        (format!("ppt/slideLayouts/slideLayout{n}.xml"), layout),
        (
            format!("ppt/slideLayouts/_rels/slideLayout{n}.xml.rels"),
            rels(&[(
                "rId1",
                "slideMaster",
                &format!("../slideMasters/slideMaster{n}.xml"),
            )]),
        ),
        (format!("ppt/slides/slide{n}.xml"), slide),
        (
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels(&[("rId1", "slideLayout", &layout_target)]),
        ),
        (format!("ppt/theme/theme{n}.xml"), theme.to_vec()),
    ]
}

/// The parts every package has, for a deck of three such families: the
/// content types, the root rels, and the presentation with its rels.
fn package_parts() -> Vec<(String, Vec<u8>)> {
    let mut overrides = format!(
        r#"<Override PartName="/ppt/presentation.xml" ContentType="{CT}.presentationml.presentation.main+xml"/>"#
    );
    let mut pres_rels = Vec::new();
    for n in 1..=3 {
        for (folder, kind) in [
            ("slideMasters/slideMaster", "presentationml.slideMaster"),
            ("slideLayouts/slideLayout", "presentationml.slideLayout"),
            ("slides/slide", "presentationml.slide"),
            ("theme/theme", "theme"),
        ] {
            overrides.push_str(&format!(
                r#"<Override PartName="/ppt/{folder}{n}.xml" ContentType="{CT}.{kind}+xml"/>"#
            ));
        }
        pres_rels.push((
            format!("rId{n}"),
            "slideMaster",
            format!("slideMasters/slideMaster{n}.xml"),
        ));
        pres_rels.push((
            format!("rId{}", n + 3),
            "slide",
            format!("slides/slide{n}.xml"),
        ));
    }
    let pres_rels: Vec<(&str, &str, &str)> = pres_rels
        .iter()
        .map(|(id, kind, target)| (id.as_str(), *kind, target.as_str()))
        .collect();
    vec![
        (
            "[Content_Types].xml".to_string(),
            xml(&format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{overrides}</Types>"#
            )),
        ),
        (
            "_rels/.rels".to_string(),
            rels(&[("rId1", "officeDocument", "ppt/presentation.xml")]),
        ),
        (
            "ppt/presentation.xml".to_string(),
            xml(&format!(
                r#"<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/><p:sldMasterId id="2147483660" r:id="rId2"/><p:sldMasterId id="2147483670" r:id="rId3"/></p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId4"/><p:sldId id="257" r:id="rId5"/><p:sldId id="258" r:id="rId6"/></p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
            )),
        ),
        (
            "ppt/_rels/presentation.xml.rels".to_string(),
            rels(&pres_rels),
        ),
    ]
}

/// Three masters, one layout and one slide each:
///
/// * master 1 (boxes at x = 500000) has a **title and text** layout;
/// * master 2 (boxes at x = 700000) has a **picture with caption** layout;
/// * master 3 has no boxes at all, and one layout with none either.
///
/// Slide `n` (0-based) is on master `n + 1`.
fn three_master_deck() -> Vec<u8> {
    let theme = corpus_theme();
    let title = placeholder(2, r#"type="title""#, None);
    let families = [
        (
            master(Some(500_000), 2_147_483_649),
            layout(
                Some("tx"),
                &(title.clone() + &placeholder(3, r#"type="body" idx="1""#, None)),
            ),
        ),
        (
            master(Some(700_000), 2_147_483_661),
            layout(
                Some("picTx"),
                &(title
                    + &placeholder(3, r#"type="pic" idx="1""#, Some(700_000))
                    + &placeholder(4, r#"type="body" idx="2""#, Some(5_000_000))),
            ),
        ),
        (master(None, 2_147_483_671), layout(None, "")),
    ];
    let mut all = package_parts();
    for (i, (master, layout)) in families.into_iter().enumerate() {
        all.append(&mut family(i + 1, master, layout, &theme));
    }
    build_zip(&all)
}

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("the hand-built deck opens")
}

fn part_text(bytes: &[u8], name: &str) -> String {
    let package = Package::open(bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("the edited package re-opens");
    let part = package
        .part(name)
        .unwrap_or_else(|| panic!("no part {name}"));
    String::from_utf8(part.bytes().to_vec()).expect("an XML part is UTF-8")
}

/// The number in the `…/{stem}N.xml` a rels part's one relationship
/// names. The stem is in the relationship's type as well, so the number
/// is what follows its LAST appearance.
fn target_number(rels: &str, stem: &str) -> u32 {
    let rest = rels.rsplit(stem).next().unwrap_or("");
    rest.split('.')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no {stem}N.xml in {rels}"))
}

/// What `add_slide{layout, near}` did to the deck: the layout the new
/// (fourth) slide is on, the master that layout belongs to, and how many
/// layouts the deck has now.
fn added(layout: &str, near: Option<u32>) -> (u32, u32, usize, Engine) {
    let original = three_master_deck();
    let mut engine = open_engine(&original);
    let near = near.map_or_else(String::new, |n| format!(r#","near":{n}"#));
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"add_slide":{{"layout":"{layout}"{near}}}}}]}}"#
        ))
        .unwrap_or_else(|e| panic!("{layout}{near}: {}", e.record()));
    let after = engine.document_bytes().to_vec();
    verify_no_silent_loss(&original, &after, engine.last_changeset())
        .unwrap_or_else(|e| panic!("{layout}{near}: an undeclared change: {e:?}"));
    for slide in 0..4 {
        engine
            .render_png(slide, "{}")
            .unwrap_or_else(|e| panic!("{layout}{near}: slide {slide} does not draw: {e:?}"));
    }
    let on = target_number(
        &part_text(&after, "/ppt/slides/_rels/slide4.xml.rels"),
        "slideLayout",
    );
    let of = target_number(
        &part_text(
            &after,
            &format!("/ppt/slideLayouts/_rels/slideLayout{on}.xml.rels"),
        ),
        "slideMaster",
    );
    let package = Package::open(&after, &OpcLimits::default(), &XmlLimits::default()).unwrap();
    let layouts = package
        .parts()
        .iter()
        .filter(|p| p.name().starts_with("/ppt/slideLayouts/slideLayout"))
        .count();
    (on, of, layouts, engine)
}

/// A kind the slide's own master has is found there; a kind it lacks is
/// BUILT there, even when another master has one.
#[test]
fn a_new_slide_stays_on_the_design_of_the_slide_beside_it() {
    // Master 1 has title-and-text: found, nothing built.
    let (on, of, layouts, _) = added("title_text", Some(0));
    assert_eq!((on, of, layouts), (1, 1, 3));
    // Master 2 has picture-with-caption: found.
    let (on, of, layouts, _) = added("picture_caption", Some(1));
    assert_eq!((on, of, layouts), (2, 2, 3));

    // Master 1 has no picture layout. Master 2 does -- and is not used:
    // one is built on master 1.
    let (on, of, layouts, mut engine) = added("picture_caption", Some(0));
    assert_eq!(
        (on, of, layouts),
        (4, 1, 4),
        "built on the slide's own master"
    );
    let rows = engine.slide_shapes_json(3).unwrap();
    assert!(
        rows.contains(r#""x":500000"#),
        "the title is where master 1 puts it: {rows}"
    );
    assert!(
        !rows.contains(r#""x":700000"#),
        "and nothing is where master 2 would: {rows}"
    );
    // Its id is past every master's and layout's in the deck.
    let master = part_text(
        engine.document_bytes(),
        "/ppt/slideMasters/slideMaster1.xml",
    );
    assert!(master.contains(r#"id="2147483672""#), "{master}");

    // And the other way about: master 2 has no title-and-text.
    let (on, of, layouts, mut engine) = added("title_text", Some(1));
    assert_eq!((on, of, layouts), (4, 2, 4));
    let rows = engine.slide_shapes_json(3).unwrap();
    assert!(
        rows.contains(r#""x":700000"#),
        "the boxes are where master 2 puts them: {rows}"
    );
}

/// A master with no title and body of its own gives a layout nothing to
/// take after: a slide beside one of its slides may use another master's.
#[test]
fn a_master_with_no_boxes_borrows_and_never_hosts_what_another_can() {
    // Its own empty layout IS a blank slide's layout.
    let (on, of, layouts, _) = added("blank", Some(2));
    assert_eq!((on, of, layouts), (3, 3, 3));
    // The other kinds are found on the masters that have them...
    let (on, of, layouts, _) = added("title_text", Some(2));
    assert_eq!((on, of, layouts), (1, 1, 3));
    let (on, of, layouts, _) = added("picture_caption", Some(2));
    assert_eq!((on, of, layouts), (2, 2, 3));
    // ...and one no master has is built on the first master that has a
    // title and a body for its boxes to follow.
    let (on, of, layouts, _) = added("two_columns", Some(2));
    assert_eq!((on, of, layouts), (4, 1, 4));
}

/// With no slide named, the last slide is the one matched.
#[test]
fn with_no_slide_named_the_last_slide_is_matched() {
    let (.., named) = added("title_text", Some(2));
    let (.., unnamed) = added("title_text", None);
    assert_eq!(named.document_bytes(), unnamed.document_bytes());
    let (.., first) = added("picture_caption", Some(0));
    let (.., last) = added("picture_caption", None);
    assert_ne!(first.document_bytes(), last.document_bytes());
}
