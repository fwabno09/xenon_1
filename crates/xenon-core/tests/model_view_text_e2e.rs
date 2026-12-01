//! Real end-to-end proof for [`xenon_core::engine::Engine::model_view`]'s
//! `"text"` query kind (App L C.6.2: `text{object_id}` -> "paragraphs/runs
//! with resolved props + provenance and per-run source keys ... for
//! transaction targeting").
//!
//! **What this file is actually for.** Every field in the `"text"`
//! response is read straight off a real, already-independently-callable
//! resolver in [`xenon_core::text`] ([`resolve_slide_paragraph_aligns_
//! with_provenance`] for `paragraphs[].{index, props.align, provenance.
//! align}`, [`resolve_slide_text_runs_with_chain`] for `runs[].{key,
//! text, props.sz_centipt, props.color}`, [`resolve_slide_run_styles`]
//! for `runs[].props.{b, i, u, strike}`). This file proves those wires
//! actually hold together on a real corpus fixture, derived (not
//! fabricated from scratch — `crates/xenon-core/src/engine.rs`'s own
//! `with_replaced_member` test helper doc comment states why: "the same
//! real IO-A5/IO-A7 reader+writer machinery ... rather than checking a
//! new fixture into `corpus/`") from `corpus/00_smoke/one-title.pptx` by
//! swapping in a slide/layout/master/presentation body that exercises
//! every real tier of the paragraph-alignment chain on one shape's seven
//! paragraphs, each landing on a different tier by construction (each
//! paragraph sits at a different `a:pPr@lvl`, so its own nearer tiers are
//! genuinely silent at that level — a real `<a:lstStyle>`/`<p:txStyles>`
//! entry only ever answers the ONE level it names).
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_core::text::{
    resolve_slide_paragraph_aligns_with_provenance, resolve_slide_run_styles,
    resolve_slide_text_runs_with_chain,
};
use xenon_core::theme::{effective_clr_map, read_clr_map, read_color_scheme, read_font_scheme};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;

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

fn open_engine(bytes: &[u8]) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes,
    }];
    Engine::open(&blobs, "{}").expect("open a real, valid deck through the Engine facade")
}

/// Same real container round-trip helper `model_view_shape_e2e.rs`/
/// `crate::engine`'s own test module already document (duplicated here
/// for the same reason stated there: no test-support crate exists in this
/// workspace) — replaces exactly one member's bytes, carrying every other
/// member through as an untouched raw copy (original method/CRC/
/// compressed bytes).
fn with_replaced_member(original: &[u8], target_name: &str, new_bytes: Vec<u8>) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len());
    let mut replaced = false;
    for entry in &inventory.members {
        if entry.name_raw == target_name.as_bytes() {
            replaced = true;
            members.push(compress_member(entry.name_raw.clone(), &new_bytes));
        } else {
            let raw = read_member_raw_bytes(original, entry, &limits)
                .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    assert!(
        replaced,
        "target member {target_name:?} was not found in the real archive's own inventory"
    );
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// The B.4 shape-id formula, applied here exactly as
/// [`ObjectId::derive_shape`]'s own doc comment states it — this file
/// never hand-copies a hex string out of a fixture dump.
fn expected_shape_id(part_name: &str, cnvpr_id: u32) -> String {
    ObjectId::derive_shape(part_name, cnvpr_id).to_hex()
}

const SLIDE1_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Title 1"/>
          <p:cNvSpPr>
            <a:spLocks noGrp="1"/>
          </p:cNvSpPr>
          <p:nvPr>
            <p:ph type="title"/>
          </p:nvPr>
        </p:nvSpPr>
        <p:spPr/>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle>
            <a:lvl1pPr algn="r"/>
          </a:lstStyle>
          <a:p>
            <a:pPr algn="ctr"/>
            <a:r>
              <a:rPr lang="en-US" sz="4400" b="1" i="1" u="sng" strike="sngStrike">
                <a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
              </a:rPr>
              <a:t>Own Aligned Title</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>ShapeListStyle Right</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:pPr lvl="1"/>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Layout Justify</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:pPr lvl="2"/>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>Master Distribute</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:pPr lvl="3"/>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>MasterTxStylesCenter</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:pPr lvl="4"/>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>PresentationDefaultRight</a:t>
            </a:r>
          </a:p>
          <a:p>
            <a:pPr lvl="5"/>
            <a:r>
              <a:rPr lang="en-US"/>
              <a:t>FallbackLeft</a:t>
            </a:r>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

const SLIDE_LAYOUT1_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld name="Title Only">
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Title 1"/>
          <p:cNvSpPr>
            <a:spLocks noGrp="1"/>
          </p:cNvSpPr>
          <p:nvPr>
            <p:ph type="title"/>
          </p:nvPr>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="457200"/>
            <a:ext cx="10363200" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle>
            <a:lvl2pPr algn="just"/>
          </a:lstStyle>
          <a:p>
            <a:endParaRPr lang="en-US"/>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sldLayout>
"#;

const SLIDE_MASTER1_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr>
        <a:xfrm>
          <a:off x="0" y="0"/>
          <a:ext cx="0" cy="0"/>
          <a:chOff x="0" y="0"/>
          <a:chExt cx="0" cy="0"/>
        </a:xfrm>
      </p:grpSpPr>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="Title Placeholder 1"/>
          <p:cNvSpPr>
            <a:spLocks noGrp="1"/>
          </p:cNvSpPr>
          <p:nvPr>
            <p:ph type="title"/>
          </p:nvPr>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="457200" y="274638"/>
            <a:ext cx="8229600" cy="1143000"/>
          </a:xfrm>
          <a:prstGeom prst="rect">
            <a:avLst/>
          </a:prstGeom>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle>
            <a:lvl3pPr algn="dist"/>
          </a:lstStyle>
          <a:p>
            <a:endParaRPr lang="en-US"/>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst>
    <p:sldLayoutId id="2147483649" r:id="rId1"/>
  </p:sldLayoutIdLst>
  <p:txStyles>
    <p:titleStyle>
      <a:lvl4pPr algn="ctr"/>
    </p:titleStyle>
  </p:txStyles>
</p:sldMaster>
"#;

const PRESENTATION_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst>
    <p:sldMasterId id="2147483648" r:id="rId1"/>
  </p:sldMasterIdLst>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:notesSz cx="6858000" cy="9144000"/>
  <p:defaultTextStyle>
    <a:lvl5pPr algn="r"/>
  </p:defaultTextStyle>
</p:presentation>
"#;

/// Derive a controlled fixture from `one-title.pptx`: its single "Title 1"
/// placeholder gets seven paragraphs, each at a different `a:pPr@lvl`
/// (0..5, the last one twice — see the module doc comment), designed so
/// each paragraph's own resolved alignment comes from a genuinely
/// different tier of the chain: own `a:pPr@algn`, the shape's own
/// `a:lstStyle`, the layout placeholder's own `a:lstStyle`, the master
/// placeholder's own `a:lstStyle`, the master `p:txStyles/p:titleStyle`
/// tier, the presentation's own `p:defaultTextStyle`, and finally the
/// hardcoded `Left` default (nothing authored anywhere).
fn text_chain_fixture() -> Vec<u8> {
    let original = corpus_pptx("one-title.pptx");
    let with_slide = with_replaced_member(
        &original,
        "ppt/slides/slide1.xml",
        SLIDE1_XML.as_bytes().to_vec(),
    );
    let with_layout = with_replaced_member(
        &with_slide,
        "ppt/slideLayouts/slideLayout1.xml",
        SLIDE_LAYOUT1_XML.as_bytes().to_vec(),
    );
    let with_master = with_replaced_member(
        &with_layout,
        "ppt/slideMasters/slideMaster1.xml",
        SLIDE_MASTER1_XML.as_bytes().to_vec(),
    );
    with_replaced_member(
        &with_master,
        "ppt/presentation.xml",
        PRESENTATION_XML.as_bytes().to_vec(),
    )
}

/// The real, independent resolution this file cross-checks `model_view`'s
/// own `"text"` response against: open `pptx_bytes` fresh (a second,
/// separate `Package::open`, not anything `Engine` retains), lift the
/// slide/layout/master by hand, and call the exact three resolvers
/// `Engine::model_view_text` itself calls.
struct IndependentResolution {
    aligns: Vec<xenon_core::text::ResolvedParagraphAlignProvenance>,
    text_runs: Vec<xenon_core::text::ResolvedTextRun>,
    run_styles: Vec<xenon_core::text::ResolvedRunStyle>,
}

fn independently_resolve(pptx_bytes: &[u8], slide_part: &str) -> IndependentResolution {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("open the real package");

    let slide_tree = package
        .part(slide_part)
        .expect("real slide part exists")
        .xml(&xml_limits)
        .expect("real slide XML parses");
    let mut diags = Vec::new();
    let lifted = lift_part(slide_tree, slide_part, &mut diags)
        .expect("lift succeeds")
        .expect("slide part is shape-bearing");

    let layout_name = package
        .rel_graph()
        .edges_from(slide_part)
        .into_iter()
        .find(|e| e.type_uri.ends_with("/slideLayout"))
        .and_then(|e| e.navigable_target())
        .map(String::from);
    let layout_tree = layout_name.as_deref().and_then(|n| {
        let part = package.part(n)?;
        let tree = part.xml(&xml_limits).ok()?;
        let mut diags = Vec::new();
        lift_part(tree, n, &mut diags)
            .ok()
            .flatten()
            .map(|l| l.tree)
    });
    let master_name = layout_name.as_deref().and_then(|ln| {
        package
            .rel_graph()
            .edges_from(ln)
            .into_iter()
            .find(|e| e.type_uri.ends_with("/slideMaster"))
            .and_then(|e| e.navigable_target())
            .map(String::from)
    });
    let master_shape_tree = master_name.as_deref().and_then(|n| {
        let part = package.part(n)?;
        let tree = part.xml(&xml_limits).ok()?;
        let mut diags = Vec::new();
        lift_part(tree, n, &mut diags)
            .ok()
            .flatten()
            .map(|l| l.tree)
    });
    let master_raw = master_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());
    let theme_name = master_name.as_deref().and_then(|m| {
        package
            .rel_graph()
            .edges_from(m)
            .into_iter()
            .find(|e| e.type_uri.ends_with("/theme"))
            .and_then(|e| e.navigable_target())
            .map(String::from)
    });
    let theme_raw = theme_name
        .as_deref()
        .and_then(|n| package.part(n))
        .and_then(|p| p.xml(&xml_limits).ok());
    let presentation_raw = xenon_core::presentation::presentation_raw_tree(&package, &xml_limits);

    let master_map = master_name
        .as_deref()
        .and_then(|m| package.part(m))
        .and_then(|p| p.xml(&xml_limits).ok())
        .and_then(read_clr_map)
        .unwrap_or_default();
    let clr_map = effective_clr_map(Some(slide_tree), &master_map);
    let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();
    let font_scheme = theme_raw.map(read_font_scheme).unwrap_or_default();

    let aligns = resolve_slide_paragraph_aligns_with_provenance(
        &lifted.tree,
        layout_tree.as_ref(),
        master_shape_tree.as_ref(),
        master_raw,
        presentation_raw,
    );
    let text_runs = resolve_slide_text_runs_with_chain(
        &lifted.tree,
        layout_tree.as_ref(),
        master_shape_tree.as_ref(),
        master_raw,
        Some(slide_tree),
        presentation_raw,
        &clr_map,
        &scheme,
    );
    let run_styles = resolve_slide_run_styles(&lifted.tree, &font_scheme);

    IndependentResolution {
        aligns,
        text_runs,
        run_styles,
    }
}

/// The full seven-tier walk: every paragraph's own `index`/`align`/
/// `provenance` and paragraph 0's own run (`bold`/`italic`/`underline`/
/// `strike`/color all authored) match what an independent call to
/// [`resolve_slide_paragraph_aligns_with_provenance`]/
/// [`resolve_slide_text_runs_with_chain`]/[`resolve_slide_run_styles`]
/// computes for the identical shape, over a second, freshly-opened
/// `Package`.
#[test]
fn model_view_text_resolves_every_real_align_tier_and_run_style_on_the_derived_fixture() {
    let bytes = text_chain_fixture();
    let slide_part = "/ppt/slides/slide1.xml";
    let object_id = expected_shape_id(slide_part, 2);

    let mut engine = open_engine(&bytes);
    let response = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{object_id}"}}"#))
        .expect("query the real Title 1 shape's text");

    assert!(
        response.contains(r#""modelview_version":"0.1","kind":"text""#),
        "{response}"
    );
    assert!(
        response.contains(&format!(r#""object_id":"{object_id}""#)),
        "{response}"
    );
    assert!(
        !response.contains("\"font\""),
        "font substitution is out of scope: {response}"
    );

    // Paragraph 0: own direct `a:pPr@algn="ctr"`.
    assert!(
        response.contains(r#"{"index":0,"props":{"align":"ctr","provenance":{"align":"own"}}"#),
        "{response}"
    );
    // Paragraph 0's own run: every direct property authored. Its typeface
    // is the one thing here it does NOT author: a title placeholder
    // inherits the theme's major font, and the view reports that name.
    // A paragraph's bullet is reported after its runs. None is authored in
    // this fixture, and all seven paragraphs say so.
    assert_eq!(
        response.matches(r#""bullet":"none""#).count(),
        7,
        "{response}"
    );
    let run0_key = format!("{object_id}:p0:r0");
    assert!(
        response.contains(&format!(
            r#"{{"key":"{run0_key}","text":"Own Aligned Title","props":{{"sz_centipt":4400,"b":true,"i":true,"u":"single","strike":"single","color":{{"kind":"solid","srgb":"FF0000","alpha":255}}}},"typeface":"Calibri Light","highlight":null}}"#
        )),
        "{response}"
    );

    // Paragraph 1: the SHAPE's own `a:lstStyle` (lvl1pPr algn="r").
    assert!(
        response.contains(r#"{"index":1,"props":{"align":"r","provenance":{"align":"lstStyle"}}"#),
        "{response}"
    );
    // Paragraph 2 (lvl=1): the LAYOUT placeholder's own lstStyle lvl2pPr.
    assert!(
        response.contains(r#"{"index":2,"props":{"align":"just","provenance":{"align":"layout"}}"#),
        "{response}"
    );
    // Paragraph 3 (lvl=2): the MASTER placeholder's own lstStyle lvl3pPr.
    assert!(
        response.contains(r#"{"index":3,"props":{"align":"dist","provenance":{"align":"master"}}"#),
        "{response}"
    );
    // Paragraph 4 (lvl=3): the master p:txStyles/titleStyle lvl4pPr tier --
    // App L C.6.2's own worked-example spelling.
    assert!(
        response.contains(
            r#"{"index":4,"props":{"align":"ctr","provenance":{"align":"master.titleStyle.lvl4"}}"#
        ),
        "{response}"
    );
    // Paragraph 5 (lvl=4): the presentation's own p:defaultTextStyle lvl5pPr.
    assert!(
        response.contains(
            r#"{"index":5,"props":{"align":"r","provenance":{"align":"presentation.defaultTextStyle"}}"#
        ),
        "{response}"
    );
    // Paragraph 6 (lvl=5): nothing anywhere -- the hardcoded Left default.
    assert!(
        response.contains(r#"{"index":6,"props":{"align":"l","provenance":{"align":"default"}}"#),
        "{response}"
    );

    // Every non-paragraph-0 run's own direct properties are unauthored:
    // plain, black, default-sized.
    for (i, text) in [
        (1, "ShapeListStyle Right"),
        (2, "Layout Justify"),
        (3, "Master Distribute"),
        (4, "MasterTxStylesCenter"),
        (5, "PresentationDefaultRight"),
        (6, "FallbackLeft"),
    ] {
        let key = format!("{object_id}:p{i}:r0");
        assert!(
            response.contains(&format!(
                r#"{{"key":"{key}","text":"{text}","props":{{"sz_centipt":4400,"b":false,"i":false,"u":"none","strike":"none","color":{{"kind":"solid","srgb":"000000","alpha":255}}}},"typeface":"Calibri Light","highlight":null}}"#
            )),
            "paragraph {i}'s own run must be plain/black/unstyled: {response}"
        );
    }

    // Cross-check every paragraph's align/provenance and paragraph 0's own
    // run style against a fully independent resolution.
    let independent = independently_resolve(&bytes, slide_part);
    let object_id_bin = ObjectId::derive_shape(slide_part, 2);
    let shape_aligns: Vec<_> = independent
        .aligns
        .iter()
        .filter(|a| a.shape_id == object_id_bin)
        .collect();
    assert_eq!(shape_aligns.len(), 7);
    let expected_tiers = [
        ("own", xenon_model::tree::AlignKind::Center),
        ("lstStyle", xenon_model::tree::AlignKind::Right),
        ("layout", xenon_model::tree::AlignKind::Justify),
        ("master", xenon_model::tree::AlignKind::Distribute),
        (
            "master.titleStyle.lvl4",
            xenon_model::tree::AlignKind::Center,
        ),
        (
            "presentation.defaultTextStyle",
            xenon_model::tree::AlignKind::Right,
        ),
        ("default", xenon_model::tree::AlignKind::Left),
    ];
    for (entry, (expected_provenance, expected_align)) in
        shape_aligns.iter().zip(expected_tiers.iter())
    {
        assert_eq!(
            entry.provenance, *expected_provenance,
            "independent resolution: {entry:?}"
        );
        assert_eq!(
            entry.align, *expected_align,
            "independent resolution: {entry:?}"
        );
    }

    let run0 = independent
        .text_runs
        .iter()
        .find(|r| r.shape_id == object_id_bin && r.paragraph_index == 0 && r.run_index == 0)
        .expect("paragraph 0's own run resolves independently too");
    assert_eq!(run0.text, "Own Aligned Title");
    assert_eq!(run0.sz_centipt, 4400);
    assert_eq!(
        (run0.color.r, run0.color.g, run0.color.b, run0.color.a),
        (255, 0, 0, 255)
    );
    let style0 = independent
        .run_styles
        .iter()
        .find(|s| s.shape_id == object_id_bin && s.paragraph_index == 0 && s.run_index == 0)
        .expect("paragraph 0's own run style resolves independently too");
    assert!(style0.bold);
    assert!(style0.italic);
    assert_eq!(
        style0.underline,
        xenon_raster::backend::TextDecoration::Single
    );
    assert_eq!(style0.strike, xenon_raster::backend::TextDecoration::Single);
}

/// App L C.6.2's `E_UNKNOWN_OBJECT`: a well-formed but non-existent
/// `object_id`, against a real, opened deck.
#[test]
fn model_view_text_unknown_object_id_is_e_unknown_object() {
    let mut engine = open_engine(&corpus_pptx("one-title.pptx"));
    let err = engine
        .model_view(r#"{"kind":"text","object_id":"00000000000000000000000000000000"}"#)
        .expect_err("a well-formed but non-existent object_id must be rejected");
    assert_eq!(err.code(), 7);
    assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
}

/// A `"text"` query with no `object_id` field at all is a malformed
/// request (App L C.6.2: `E_QUERY`), not a panic or a silent
/// `E_UNKNOWN_OBJECT`.
#[test]
fn model_view_text_missing_object_id_is_e_query() {
    let mut engine = open_engine(&corpus_pptx("one-title.pptx"));
    let err = engine
        .model_view(r#"{"kind":"text"}"#)
        .expect_err("a missing object_id must be rejected");
    assert_eq!(err.code(), 11);
    assert_eq!(err.name(), "E_QUERY");
    assert!(err.message().contains("object_id"));
}

/// A shape with no `p:txBody` at all (this fixture has none such, but a
/// picture/group/graphicFrame object_id is the same "recognized node kind,
/// not covered by this slice" case `"shape"` already draws) is `E_QUERY`,
/// not a panic — probed here against `ascii-text.pptx`'s real single
/// shape, which DOES have text, just to keep this file's own coverage
/// anchored to real, checked-in fixtures without inventing an unsupported-
/// node-kind fixture: the true value of this test is
/// `model_view_text_unknown_object_id_is_e_unknown_object` and
/// `model_view_text_missing_object_id_is_e_query` above, so this test only
/// pins that a real, ordinary text-bearing shape still answers normally
/// through this second fixture too (a light regression net, not new
/// coverage).
#[test]
fn model_view_text_answers_a_real_single_paragraph_single_run_shape() {
    let bytes = corpus_pptx("ascii-text.pptx");
    let slide_part = "/ppt/slides/slide1.xml";
    let object_id = expected_shape_id(slide_part, 2);

    let mut engine = open_engine(&bytes);
    let response = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{object_id}"}}"#))
        .expect("query a real shape's object_id");
    assert!(response.contains(r#""paragraphs":["#), "{response}");
    assert!(!response.contains("\"font\""), "{response}");
}
