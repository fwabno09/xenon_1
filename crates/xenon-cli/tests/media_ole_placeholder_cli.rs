//! Real-CLI, real-file end-to-end proof for SPEC-17 MEDIA-REQ-3's own
//! OLE/embedded-object "framed placeholder" (`crates/xenon-raster/src/
//! placeholder.rs`'s `ole_object_placeholder`): run the actual compiled
//! `xenon` binary (`env!("CARGO_BIN_EXE_xenon")`, the same posture
//! `render_cli.rs`/the sibling `media_emf_placeholder_cli.rs` both already
//! establish) against a real, on-disk `.pptx` file containing a genuine
//! OLE-classified `p:graphicFrame` inside its slide's real `p:spTree`, and
//! check the produced PNG's own real pixels.
//!
//! **A genuinely different asset class than `media_emf_placeholder_cli.rs`'s
//! own EMF-backed `p:pic`**: before this round, a `p:graphicFrame` painted
//! **nothing at all**, regardless of what it framed (`xenon_core::
//! shape_kind::slide_unpaintable_ids` unconditionally removed every
//! `GraphicFrame` from the raster-bound scene — `xenon_model::tree::
//! GraphicFrame`'s own doc comment: "nothing paints for a `GraphicFrame`
//! yet"). That prior round's own EMF fixture doc comment records finding
//! a real EMF part living *inside* a `p:graphicFrame`'s `a:graphicData` in
//! the wider `Test_Examples/` corpus (`lo_oox_graphic-stroke.pptx`) and
//! explicitly noting it was **not reachable** by that round's own `p:pic`-
//! only fix for exactly this reason — this file closes that other half,
//! for the OLE/embedded-object sub-kind SPEC-17's own asset-class table
//! names its own row for.
//!
//! **Why this fixture is hand-built rather than a `corpus/00_smoke/` or
//! `Test_Examples/` file**: same posture as the EMF sibling test — this
//! reuses `corpus/00_smoke/minimal.pptx`'s own exact, already-proven-valid
//! non-slide parts (transcribed byte-for-byte), with one real
//! `p:graphicFrame`/`a:graphicData`/`p:oleObj` added to the slide's own
//! `p:spTree`, the same "hand-built but real-OPC-shaped" posture this
//! workspace's own test helpers already establish.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xenon-cli-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn run_xenon(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xenon"))
        .args(args)
        .output()
        .expect("spawn the built xenon binary")
}

/// Minimal stored-only (uncompressed) ZIP writer — the identical helper
/// `media_emf_placeholder_cli.rs` (this crate's own sibling test) already
/// carries its own copy of, reproduced here for the same "no shared
/// `tests/common` module across separate integration-test compilation
/// units" reason that file's own doc comment states.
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

const CONTENT_TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst>
    <p:sldMasterId id="2147483648" r:id="rId1"/>
  </p:sldMasterIdLst>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#;

const PRESENTATION_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

const SLIDE_LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

const SLIDE_LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld name="Blank">
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sldLayout>"#;

const SLIDE_MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

const SLIDE_MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst>
    <p:sldLayoutId id="2147483649" r:id="rId1"/>
  </p:sldLayoutIdLst>
</p:sldMaster>"#;

const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Xenon Minimal">
  <a:themeElements>
    <a:clrScheme name="Xenon Minimal">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Xenon Minimal">
      <a:majorFont>
        <a:latin typeface="Calibri Light"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Calibri"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Xenon Minimal">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject" Target="../embeddings/oleObject1.bin"/>
</Relationships>"#;

/// The one real change from `corpus/00_smoke/minimal.pptx`'s own slide:
/// one `p:graphicFrame` added inside `p:spTree`, its `a:graphicData@uri`
/// naming the OLE/embedded-object graphic type
/// (`xenon_core::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI`) and its nested
/// `p:oleObj` pointing at `rId2` (the new embeddings part) — positioned at
/// exactly `(96,96)`-`(288,192)` in device pixels at the CLI's default
/// (unscaled) render, the identical bounds `media_emf_placeholder_cli.rs`'s
/// own `p:pic` fixture uses, for the same "exact multiples of `9525`,
/// lands on whole-pixel boundaries" reason that file's own doc comment
/// states.
const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr>
          <p:cNvPr id="2" name="Embedded Object"/>
          <p:cNvGraphicFramePr/>
          <p:nvPr/>
        </p:nvGraphicFramePr>
        <p:xfrm>
          <a:off x="914400" y="914400"/>
          <a:ext cx="1828800" cy="914400"/>
        </p:xfrm>
        <a:graphic>
          <a:graphicData uri="http://schemas.openxmlformats.org/presentationml/2006/ole">
            <p:oleObj name="Object" r:id="rId2" imgW="1828800" imgH="914400" progId="Package">
              <p:embed/>
            </p:oleObj>
          </a:graphicData>
        </a:graphic>
      </p:graphicFrame>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>"#;

/// A non-OLE `p:graphicFrame` (chart `a:graphicData@uri`) at the identical
/// bounds — the regression check this file's own second test uses to
/// prove the new placeholder behavior is scoped to the OLE sub-kind only,
/// not every `GraphicFrame` indiscriminately.
const CHART_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr>
          <p:cNvPr id="2" name="Chart"/>
          <p:cNvGraphicFramePr/>
          <p:nvPr/>
        </p:nvGraphicFramePr>
        <p:xfrm>
          <a:off x="914400" y="914400"/>
          <a:ext cx="1828800" cy="914400"/>
        </p:xfrm>
        <a:graphic>
          <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
            <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId2"/>
          </a:graphicData>
        </a:graphic>
      </p:graphicFrame>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>"#;

const CHART_SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/>
</Relationships>"#;

/// A real Compound File Binary header (see `crates/xenon-opc/tests/
/// media_ole_class_preservation.rs`'s own `build_minimal_ole_payload` for
/// the byte-by-byte account) — this render test never reads this part's
/// own bytes at all (SPEC-17: "placeholder render = bounds + type label
/// from the relationship, never from parsing the payload"), included only
/// so the fixture is a real, dangling-rel-free package.
fn build_minimal_ole_payload() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    out.extend_from_slice(&[0u8; 504]);
    out
}

fn build_ole_fixture() -> Vec<u8> {
    let ole_bytes = build_minimal_ole_payload();
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            SLIDE_LAYOUT_RELS,
        ),
        ("ppt/slideLayouts/slideLayout1.xml", SLIDE_LAYOUT_XML),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            SLIDE_MASTER_RELS,
        ),
        ("ppt/slideMasters/slideMaster1.xml", SLIDE_MASTER_XML),
        ("ppt/theme/theme1.xml", THEME_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/embeddings/oleObject1.bin", &ole_bytes),
    ];
    build_zip(&members)
}

/// Same package, but the slide is [`CHART_SLIDE_XML`] instead — a chart-
/// classified `p:graphicFrame`, not OLE, at the identical bounds.
fn build_chart_fixture() -> Vec<u8> {
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            SLIDE_LAYOUT_RELS,
        ),
        ("ppt/slideLayouts/slideLayout1.xml", SLIDE_LAYOUT_XML),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            SLIDE_MASTER_RELS,
        ),
        ("ppt/slideMasters/slideMaster1.xml", SLIDE_MASTER_XML),
        ("ppt/theme/theme1.xml", THEME_XML),
        ("ppt/slides/_rels/slide1.xml.rels", CHART_SLIDE_RELS),
        ("ppt/slides/slide1.xml", CHART_SLIDE_XML),
        // No `ppt/charts/chart1.xml` member at all -- irrelevant to this
        // test (a chart-classified frame is never routed to any
        // placeholder paint step this round, so its own rel target is
        // never resolved/read either); the dangling rel is exactly the
        // kind of thing `xenon render`'s own best-effort degrade already
        // tolerates elsewhere in this workspace's test suite.
    ];
    build_zip(&members)
}

fn decode_png_file(path: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

fn round16(px: [u8; 4]) -> [u8; 4] {
    px.map(|c| (c / 16) * 16)
}

fn distinct_colors_in_rect(
    w: u32,
    rgba: &[u8],
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> std::collections::BTreeSet<[u8; 4]> {
    let mut set = std::collections::BTreeSet::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            set.insert(round16([rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]));
        }
    }
    set
}

/// The real, compiled-binary, real-file end-to-end proof: a genuine OLE-
/// classified `p:graphicFrame` on a real slide renders the deterministic
/// grid placeholder at exactly its own authored bounds, and nowhere else.
#[test]
fn xenon_render_paints_the_ole_placeholder_at_the_graphic_frames_own_bounds() {
    let dir = scratch_dir("ole_placeholder");
    let fixture = dir.join("ole_placeholder.pptx");
    fs::write(&fixture, build_ole_fixture()).expect("write synthetic fixture");
    let out = dir.join("out.png");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out.exists());

    let (w, h, rgba) = decode_png_file(&out);
    assert_eq!(
        (w, h),
        (1280, 720),
        "the declared 12192000x6858000 EMU slide size at default scale"
    );

    // Well inside the frame's own bounds (96,96)-(288,192): a 4px margin
    // clear of the exact xfrm boundary (a `GraphicFrame` never gets a
    // stroke at all -- see `xenon_raster::render::paint_scene`'s own doc
    // comment -- but the margin keeps this robust to any future rounding
    // changes at the exact edge regardless).
    let inside = distinct_colors_in_rect(w, &rgba, 100, 100, 284, 188);
    assert!(
        inside.len() >= 2,
        "the frame's own interior must show the genuinely structured grid \
         placeholder (>= 2 distinct colors), not a flat fill or a blank \
         interior: {inside:?}"
    );
    assert!(
        !inside.contains(&round16([255, 255, 255, 255])),
        "the placeholder must actually cover the frame's interior, not \
         leave the plain white background showing through: {inside:?}"
    );

    // Outside the frame (a region of the slide with no shape at all) --
    // must stay the plain white background, proving the placeholder is
    // scoped to the frame's own bounds, not painted canvas-wide.
    let outside = distinct_colors_in_rect(w, &rgba, 500, 500, 600, 600);
    assert_eq!(
        outside,
        std::collections::BTreeSet::from([round16([255, 255, 255, 255])]),
        "the canvas outside the frame must stay the plain white \
         background: {outside:?}"
    );
}

/// The regression check: a chart-classified `p:graphicFrame` at the exact
/// same bounds must still render as nothing at all (this round's own
/// addition is scoped to the OLE sub-kind only, per SPEC-17's own
/// asset-class table giving OLE and charts two different rows -- this
/// round implements only the former) -- proving the new OLE code path did
/// not accidentally widen into "every `GraphicFrame` now gets a
/// placeholder," which would silently misrepresent chart/SmartArt/table
/// content as "OLE" to anyone reading a rendered frame.
#[test]
fn xenon_render_still_leaves_a_non_ole_graphic_frame_completely_blank() {
    let dir = scratch_dir("chart_frame_blank");
    let fixture = dir.join("chart_frame.pptx");
    fs::write(&fixture, build_chart_fixture()).expect("write synthetic fixture");
    let out = dir.join("out.png");

    let output = run_xenon(&[
        "render",
        fixture.to_str().expect("utf8 path"),
        "-o",
        out.to_str().expect("utf8 path"),
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let (w, _h, rgba) = decode_png_file(&out);
    let region = distinct_colors_in_rect(w, &rgba, 96, 96, 288, 192);
    assert_eq!(
        region,
        std::collections::BTreeSet::from([round16([255, 255, 255, 255])]),
        "a chart-classified graphic frame must still paint nothing at all \
         at its own bounds -- unchanged pre-existing behavior, not widened \
         by this round's OLE-specific addition: {region:?}"
    );
}

// This file's own two render tests prove the placeholder paints (and is
// correctly scoped to OLE only); they do **not** prove preservation on
// their own -- a render call never touches the OPC/write layer at all.
// The real byte-preservation proof (open a fixture carrying a real OLE
// embeddings part, rewrite it via the actual OPC writer, reopen the
// rewritten bytes, confirm the part survives byte-for-byte) lives in
// `crates/xenon-opc/tests/media_ole_class_preservation.rs`, which depends
// on `xenon_opc` directly -- a dependency this crate deliberately does
// not carry (`xenon-cli` -> `xenon-core` only, per `ARCH-REQ-1`/this
// crate's own `Cargo.toml` comment, the identical reason
// `media_emf_placeholder_cli.rs`'s own closing comment already states),
// so that test cannot live here.
