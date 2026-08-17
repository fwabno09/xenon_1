//! Real-CLI, real-file end-to-end proof for SPEC-17 MEDIA-REQ-3's own
//! metafile placeholder (`crates/xenon-raster/src/placeholder.rs`): run
//! the actual compiled `xenon` binary (`env!("CARGO_BIN_EXE_xenon")`,
//! the same posture `render_cli.rs`'s own doc comment states) against a
//! real, on-disk `.pptx` file containing a genuine EMF-backed `p:pic`
//! inside its slide's real `p:spTree`, and check the produced PNG's own
//! real pixels.
//!
//! **Why this fixture is hand-built rather than a `corpus/00_smoke/` or
//! `Test_Examples/` file**: this crate's own instance searched
//! `Test_Examples/` (all 235 real `.pptx` files) for a `p:pic` with an
//! `.emf`/`.wmf` blip reachable from a slide's actual `p:spTree`, and
//! found none — the two real occurrences that exist in that corpus
//! (`lo_oox_graphic-stroke.pptx`'s `image1.emf`, and every `lo_sd_
//! activex_*.pptx`'s `.wmf` parts) are both real EMF/WMF-adjacent finds,
//! but neither is actually reachable through this engine's own modeled,
//! paintable shape tree today: the former sits inside a `p:graphicFrame`'s
//! `a:graphicData`, which `xenon_model::tree::GraphicFrame` keeps entirely
//! bag-preserved/opaque (never lifted to a `ShapeNode::Picture`); the
//! latter all live under `<p:controls>` (ActiveX fallback), a sibling of
//! `<p:spTree>`, not a descendant of it. **Update, as of the
//! `p:cSld/p:controls` + ECMA-376 Part 3 MCE slice**: that second half is
//! no longer true — `xenon_model::lift::lift_controls` now resolves each
//! control's `mc:Fallback` branch down to its `p:pic`, so those
//! `lo_sd_activex_*.pptx` `.wmf` parts ARE reachable through the modeled,
//! paintable shape list today and do render this very placeholder (see
//! `xenon-core`'s own `real_world_lo_sd_activex_picture_paints_its_mce_
//! fallback_controls`). This file's hand-built fixture is kept as-is
//! regardless: it is the only one that exercises the placeholder through
//! a real `p:spTree` `p:pic` and through the actual compiled binary. Both
//! were honest, real findings when written, not invented — this fixture
//! instead reuses `corpus/00_smoke/
//! minimal.pptx`'s own exact, already-proven-valid XML (every non-slide
//! part transcribed byte-for-byte from that checked-in fixture) with one
//! real `p:pic`/`a:blip` added to the slide's own `p:spTree`, the same
//! "hand-built but real-OPC-shaped" posture `xenon_core::image`'s own
//! `package_with_one_image` test helper and `xenon-opc`'s own package
//! tests already establish for this workspace.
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

/// Minimal stored-only (uncompressed) ZIP writer — the exact pattern
/// `xenon_core::image`'s own test module's `build_zip` uses (that
/// module's own doc comment: "there is no shared `tests/common` module
/// to import it from, since integration test files are separate crates
/// -- Rust's own limitation, not a decision to duplicate"), reproduced
/// here for the identical reason.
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

/// A real, structurally self-consistent minimal EMF (`ENHMETAHEADER` +
/// `EMR_EOF`, nothing else) — the identical construction
/// `xenon_raster::placeholder`'s and `xenon_raster::render`'s own unit
/// tests use (see either's own doc comment for the byte-by-byte
/// rationale), duplicated here per this workspace's own established
/// "no shared test module across separate compilation units" posture.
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
    out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
    out.extend_from_slice(&20u32.to_le_bytes()); // nSize
    out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
    out.extend_from_slice(&16u32.to_le_bytes()); // offPalEntries
    out.extend_from_slice(&20u32.to_le_bytes()); // nSizeLast
    assert_eq!(out.len(), 108);
    out
}

const CONTENT_TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="emf" ContentType="image/x-emf"/>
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
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/imageEmf.emf"/>
</Relationships>"#;

/// The one real change from `corpus/00_smoke/minimal.pptx`'s own slide:
/// one `p:pic` added inside `p:spTree`, its `a:blip` pointing at `rId2`
/// (the new EMF media part), positioned at exactly `(96,96)`-`(288,192)`
/// in device pixels at the CLI's default (unscaled) render — `914400`/
/// `1828800` EMU are exact multiples of `9525` (`EMU_PER_PX_AT_SCALE_1`),
/// so this rect lands on whole-pixel boundaries with no rounding drift,
/// letting the test sample specific pixel coordinates with confidence.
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
      <p:pic>
        <p:nvPicPr>
          <p:cNvPr id="2" name="EmfPicture"/>
          <p:cNvPicPr/>
          <p:nvPr/>
        </p:nvPicPr>
        <p:blipFill>
          <a:blip r:embed="rId2"/>
          <a:stretch><a:fillRect/></a:stretch>
        </p:blipFill>
        <p:spPr>
          <a:xfrm>
            <a:off x="914400" y="914400"/>
            <a:ext cx="1828800" cy="914400"/>
          </a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
      </p:pic>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>"#;

fn build_emf_fixture() -> Vec<u8> {
    let emf_bytes = build_minimal_emf();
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
        ("ppt/media/imageEmf.emf", &emf_bytes),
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

/// The real, compiled-binary, real-file end-to-end proof: a genuine EMF-
/// backed `p:pic` on a real slide renders the deterministic hatch
/// placeholder at exactly its own authored bounds, and nowhere else.
#[test]
fn xenon_render_paints_the_emf_placeholder_at_the_pictures_own_bounds() {
    let dir = scratch_dir("emf_placeholder");
    let fixture = dir.join("emf_placeholder.pptx");
    fs::write(&fixture, build_emf_fixture()).expect("write synthetic fixture");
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

    // Well inside the picture's own bounds (96,96)-(288,192): a 4px
    // margin clear of both the shape's own default hairline stroke and
    // the exact xfrm boundary.
    let inside = distinct_colors_in_rect(w, &rgba, 100, 100, 284, 188);
    assert!(
        inside.len() >= 2,
        "the picture's own interior must show the genuinely structured \
         hatch placeholder (>= 2 distinct colors), not a flat fill or a \
         blank interior: {inside:?}"
    );
    assert!(
        !inside.contains(&round16([255, 255, 255, 255])),
        "the placeholder must actually cover the picture's interior, not \
         leave the plain white background showing through: {inside:?}"
    );

    // Outside the picture (a region of the slide with no shape at all) —
    // must stay the plain white background, proving the placeholder is
    // scoped to the picture's own bounds, not painted canvas-wide.
    let outside = distinct_colors_in_rect(w, &rgba, 500, 500, 600, 600);
    assert_eq!(
        outside,
        std::collections::BTreeSet::from([round16([255, 255, 255, 255])]),
        "the canvas outside the picture must stay the plain white \
         background: {outside:?}"
    );
}

// This file's render test proves the placeholder paints; it does
// **not** prove preservation on its own — a render call never touches
// the OPC/write layer at all. The real byte-preservation proof (open
// this exact fixture, rewrite it via the actual OPC writer, reopen the
// rewritten bytes, confirm the EMF media part survives byte-for-byte)
// lives in `crates/xenon-opc/tests/media_class_preservation.rs`, which
// depends on `xenon_opc` directly — a dependency this crate
// deliberately does not carry (`xenon-cli` -> `xenon-core` only, per
// `ARCH-REQ-1`/this crate's own `Cargo.toml` comment), so that test
// cannot live here.
