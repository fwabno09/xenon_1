//! Real-CLI, real-file end-to-end proof for SPEC-17's "Video" asset-class
//! row (`crates/xenon-raster/src/placeholder.rs`'s `video_placeholder`):
//! run the actual compiled `xenon` binary (`env!("CARGO_BIN_EXE_xenon")`,
//! the same posture the sibling `media_emf_placeholder_cli.rs`/
//! `media_ole_placeholder_cli.rs` both already establish) against a real,
//! on-disk `.pptx` file containing a genuine video-classified `p:pic`
//! (`p:nvPicPr/p:nvPr/a:videoFile`) inside its slide's real `p:spTree`,
//! and check the produced PNG's own real pixels.
//!
//! **A genuinely different asset class than either sibling file's own
//! fixture**: an EMF/WMF-backed `p:pic` never decodes at all (its bytes
//! fail every recognized format check on their own merits); an OLE
//! `p:graphicFrame` has no image content whatsoever. A video-classified
//! `p:pic`, by contrast, routinely carries a perfectly real, decodable
//! PNG/JPEG poster frame in its own `p:blipFill` — this fixture's own
//! poster part is a genuine, `png::Encoder`-built, solid-red PNG that
//! *would* decode and paint if nothing else intervened (the exact same
//! decode path `xenon_raster::render`'s own
//! `image_reaches_the_backend_through_the_richest_entry_point_and_paints_real_pixels`
//! test proves generally). The property this file's first test proves is
//! therefore sharper than "a placeholder paints instead of nothing": it
//! is "the placeholder paints *instead of a poster frame that would
//! otherwise have decoded and painted just fine*" — SPEC-17's own v1.9
//! "Video/audio" subsection wording, verbatim: "v0.1 renders the
//! placeholder glyph + bounds (never the posterFrame pixels -- that
//! would require decode)."
//!
//! **Why this fixture is hand-built rather than a `Test_Examples/` file**:
//! same posture as both sibling files — this reuses `corpus/00_smoke/
//! minimal.pptx`'s own exact, already-proven-valid non-slide parts
//! (transcribed byte-for-byte), with one real `p:pic`/`a:videoFile`/
//! `p:blipFill` added to the slide's own `p:spTree` — the identical
//! "hand-built but real-OPC-shaped" posture, kept fully hermetic (no
//! dependency on the untracked, not-rights-cleared local `Test_Examples/`
//! corpus this workspace's own `render_e2e.rs` gracefully skips without).
//! The real shape (`a:videoFile` nested in `p:nvPicPr/p:nvPr`, namespaced
//! `a:` not `p:`) was confirmed this round against a genuine captured
//! fixture, `Test_Examples/pptx/poi_EmbeddedVideo.pptx`'s own
//! `ppt/slides/slide1.xml` — see `crates/xenon-core/src/shape_kind.rs`'s
//! own `VIDEO_FILE_LOCAL_NAME` doc comment for the exact provenance note.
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
/// both sibling placeholder-CLI tests carry their own copy of (see either
/// one's own doc comment for why: separate compilation units, no shared
/// `tests/common` module across integration-test crates).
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

/// A real, genuinely decodable 2x2 solid-red opaque PNG, built with the
/// same `png::Encoder` this workspace's own render pipeline (and
/// `xenon_raster::render`'s own unit tests) use — not a placeholder or an
/// invented byte pattern. This fixture's whole point is that these bytes
/// *would* decode and paint if the video classification did not override
/// the ordinary picture-paint dispatch.
fn build_real_red_poster_png() -> Vec<u8> {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("valid header");
        let red_pixels = [255u8, 0, 0, 255].repeat(4);
        writer
            .write_image_data(&red_pixels)
            .expect("valid image data");
    }
    png_bytes
}

/// A small, content-free stand-in for a real `.mp4` stream — this engine
/// never opens, sniffs, or parses video bytes at all (SPEC-17: "no stream
/// decode, no frame extraction"), so a structurally-real MP4 buys nothing
/// here; included only so the fixture is a real, dangling-rel-free
/// package, same posture the OLE sibling's own `build_minimal_ole_payload`
/// doc comment states for its own never-parsed asset class.
fn build_video_stream_bytes() -> Vec<u8> {
    b"not a real mp4 stream -- xenon-raster never reads this".to_vec()
}

const CONTENT_TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="mp4" ContentType="video/mp4"/>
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
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/poster.png"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/video" Target="../media/media1.mp4"/>
</Relationships>"#;

/// The one real change from `corpus/00_smoke/minimal.pptx`'s own slide:
/// one `p:pic` added inside `p:spTree` carrying a genuine
/// `p:nvPicPr/p:nvPr/a:videoFile` marker (`r:link="rId3"`, the video
/// stream part) alongside a normal `p:blipFill/a:blip r:embed="rId2"`
/// poster-frame reference — the exact real-world shape confirmed against
/// `Test_Examples/pptx/poi_EmbeddedVideo.pptx` this round (see
/// `crates/xenon-core/src/shape_kind.rs`'s own doc comment). Positioned at
/// exactly `(96,96)`-`(288,192)` in device pixels at the CLI's default
/// (unscaled) render — the identical bounds both sibling placeholder-CLI
/// fixtures use, for the same "exact multiples of `9525`, lands on
/// whole-pixel boundaries" reason those files' own doc comments state.
const VIDEO_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="Video 1"/>
          <p:cNvPicPr/>
          <p:nvPr>
            <a:videoFile r:link="rId3"/>
          </p:nvPr>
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

/// A `p:pic` at the identical bounds, with the identical poster PNG, but
/// with **no** `a:videoFile` marker at all — an ordinary picture. The
/// regression/scope-boundary check this file's own second test uses to
/// prove the new placeholder behavior is scoped to video-classified
/// pictures only, not every `p:pic` indiscriminately.
const PLAIN_SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
          <p:cNvPr id="2" name="PlainPicture"/>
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

/// `PLAIN_SLIDE_XML`'s own rels -- no video relationship at all (`rId3`
/// would be a dangling, never-referenced id if included, so it is simply
/// omitted).
const PLAIN_SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/poster.png"/>
</Relationships>"#;

fn build_video_fixture() -> Vec<u8> {
    let poster_png = build_real_red_poster_png();
    let video_bytes = build_video_stream_bytes();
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
        ("ppt/slides/slide1.xml", VIDEO_SLIDE_XML),
        ("ppt/media/poster.png", &poster_png),
        ("ppt/media/media1.mp4", &video_bytes),
    ];
    build_zip(&members)
}

/// Same package, but the slide is [`PLAIN_SLIDE_XML`] instead (no
/// `a:videoFile` marker) and there is no video media part at all.
fn build_plain_picture_fixture() -> Vec<u8> {
    let poster_png = build_real_red_poster_png();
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
        ("ppt/slides/_rels/slide1.xml.rels", PLAIN_SLIDE_RELS),
        ("ppt/slides/slide1.xml", PLAIN_SLIDE_XML),
        ("ppt/media/poster.png", &poster_png),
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

/// The real, compiled-binary, real-file end-to-end proof: a genuine
/// video-classified `p:pic` on a real slide renders the deterministic
/// stripe placeholder at exactly its own authored bounds -- never the
/// real, decodable, solid-red poster frame its own `p:blipFill` names.
#[test]
fn xenon_render_paints_the_video_placeholder_instead_of_the_real_poster_frame() {
    let dir = scratch_dir("video_placeholder");
    let fixture = dir.join("video_placeholder.pptx");
    fs::write(&fixture, build_video_fixture()).expect("write synthetic fixture");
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
    let red = round16([255, 0, 0, 255]);
    assert!(
        !inside.contains(&red),
        "the real poster frame's own red pixels must never appear once \
         the picture is classified video -- SPEC-17's 'never the \
         posterFrame pixels' policy: {inside:?}"
    );
    assert!(
        inside.len() >= 2,
        "the picture's own interior must show the genuinely structured \
         video-stripe placeholder (>= 2 distinct colors), not a flat fill \
         or a blank interior: {inside:?}"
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

/// The regression check: an otherwise-identical `p:pic` (same poster PNG,
/// same bounds) but with **no** `a:videoFile` marker must still render
/// its real, decodable poster frame -- proving this round's own addition
/// is scoped to video-classified pictures only, not a blanket "pictures
/// with a poster-like PNG no longer decode" regression.
#[test]
fn xenon_render_still_paints_the_real_poster_for_a_plain_non_video_picture() {
    let dir = scratch_dir("video_placeholder_scope_regression");
    let fixture = dir.join("plain_picture.pptx");
    fs::write(&fixture, build_plain_picture_fixture()).expect("write synthetic fixture");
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
    let inside = distinct_colors_in_rect(w, &rgba, 100, 100, 284, 188);
    assert_eq!(
        inside,
        std::collections::BTreeSet::from([round16([255, 0, 0, 255])]),
        "a plain (non-video) picture with a real red poster PNG must still \
         render that real red flat fill, unchanged by this round's video- \
         specific addition: {inside:?}"
    );
}

// This file's own two render tests prove the placeholder paints (and is
// correctly scoped to video-classified pictures); they do **not** prove
// preservation on their own -- a render call never touches the OPC/write
// layer at all. The real byte-preservation proof (open a fixture carrying
// a real video stream part, rewrite it via the actual OPC writer, reopen
// the rewritten bytes, confirm the part survives byte-for-byte) lives in
// `crates/xenon-opc/tests/media_video_class_preservation.rs`, which
// depends on `xenon_opc` directly -- a dependency this crate deliberately
// does not carry (`xenon-cli` -> `xenon-core` only, per `ARCH-REQ-1`/this
// crate's own `Cargo.toml` comment, the identical reason both sibling
// placeholder-CLI files' own closing comments already state), so that
// test cannot live here.
