//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! four new `prstGeom` presets, the `curvedConnector2`/`curvedConnector3`/
//! `curvedConnector4`/`curvedConnector5` family
//! (`xenon_raster::scene::PathKind::CurvedConnector2`/`CurvedConnector3`/
//! `CurvedConnector4`/`CurvedConnector5`) — the confirmed bug this round
//! fixes: `Test_Examples/pptx/lo_oox_curvedConnectors.pptx` slide1's two
//! `p:cxnSp` connector shapes (`curvedConnector5`/`curvedConnector3`)
//! rendered as plain axis-aligned-then-rotated bounding-box rectangles
//! (the `PathKind::Rect` fallback every unrecognized preset gets) instead
//! of curves, because neither name was in `xenon_core::shape_kind`'s
//! match arms at all — the identical failure mode
//! `preset_geometry_shapes_round4.rs`'s own `rightArrow`/`leftArrow` fix
//! already closed for that pair.
//!
//! This file exercises the simplest variant, `curvedConnector2` (no
//! `avLst` at all — a fixed formula, no per-shape adjustment to thread
//! through the package XML), via a single isolated `p:cxnSp` sized so its
//! own curve's exact `t=0.5` Bezier point lands on an integer device
//! pixel (`w=64,h=32` device px -- `PathKind::curve_points`'s own doc
//! comment has the fixed formula this shape's expected curve point below
//! is independently hand-evaluated from: `moveTo (0,0)`, `cubicTo
//! (32,0) (64,16) (64,32)` — the standard cubic-Bezier formula at `t=0.5`
//! gives `(44, 10)`, confirmed by an independent scratch computation, not
//! read from this crate's own implementation). `curvedConnector3`/`4`/`5`'s
//! own per-shape `adj1`/`adj2`/`adj3` threading is proven separately, at
//! the unit level, by `crates/xenon-raster/src/scene.rs`'s own
//! `curve_points_curved_connector{3,4,5}_*` tests (two of which use this
//! exact ticket's own real fixture values) — this file's own job is only
//! proving the real `.pptx` -> `xenon_core::shape_kind` -> `xenon_raster`
//! pipeline actually reaches a genuinely curved stroke, not a rectangle,
//! for a real package.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `preset_geometry_shapes_round4.rs` — this project's own established
//! precedent (that file's own doc comment says the same about round 3).
//! Its own package-building helpers are self-contained duplicates of that
//! pattern, not a shared import, for the same reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) — the same
/// byte-for-byte technique `render_e2e.rs`'s/round1-4's own `build_zip`
/// uses, duplicated here rather than shared (see this module's own doc
/// comment for why).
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

/// A minimal, complete package (content types, package rels,
/// presentation, one slide, slideLayout, slideMaster, theme) with one
/// slide holding a single 64x32px (609600x304800 EMU) `p:cxnSp`
/// (`prstGeom prst="curvedConnector2"`, no `avLst` guide needed — see
/// this module's own doc comment) — a real 4px-wide (38100 EMU) solid red
/// stroke via a direct `<a:ln>` on the connector's own `p:spPr` (no
/// `p:style`/scheme-color indirection needed, mirroring round 4's own
/// direct-fill shortcut). The slide canvas is sized to exactly this one
/// shape's own box so every device pixel maps 1:1 onto this shape's own
/// local frame with no offset arithmetic.
fn build_curved_connector2_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    // 64 x 32 px slide -- exactly this one shape's own box.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="609600" cy="304800"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:cxnSp>
      <p:nvCxnSpPr>
        <p:cNvPr id="2" name="Conn1"/>
        <p:cNvCxnSpPr/>
        <p:nvPr/>
      </p:nvCxnSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="609600" cy="304800"/></a:xfrm>
        <a:prstGeom prst="curvedConnector2"><a:avLst/></a:prstGeom>
        <a:ln w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>
      </p:spPr>
    </p:cxnSp>
  </p:spTree></p:cSld>
</p:sld>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    const LAYOUT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;

    const MASTER_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="FF0000"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_XML),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
    let info = reader.next_frame(&mut buf).expect("decode frame");
    let width = info.width;
    let height = info.height;
    buf.truncate(info.buffer_size());
    (width, height, buf)
}

const WHITE: [u8; 4] = [255, 255, 255, 255];

/// The full-stack proof: `render_slide_png_with_theme` (the exact public
/// entry point a real caller, the `xenon` CLI included, would use) on a
/// real, if hand-built, `.pptx` byte package renders `curvedConnector2`
/// as its own genuine curved stroke, not the pre-fix `PathKind::Rect`
/// bounding-box fallback.
#[test]
fn real_pptx_bytes_render_curved_connector2_as_a_curve_not_a_rectangle() {
    let bytes = build_curved_connector2_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (64, 32), "the declared 64x32px slide size");

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // A pixel painted by this 4px-wide red stroke is not necessarily pure
    // `[255,0,0,255]` at every sub-pixel-antialiased sample, but a strong
    // majority-red, fully-opaque pixel is: real background is pure white,
    // so any substantial red channel dominance with full alpha can only
    // come from this shape's own stroke.
    let is_stroke_colored = |c: [u8; 4]| c[0] > 150 && c[1] < 100 && c[2] < 100 && c[3] == 255;

    // At `w=64,h=32`, `curvedConnector2`'s own fixed fetched formula
    // (`PathKind::curve_points`'s own doc comment) is `moveTo (0,0)`,
    // `cubicTo (32,0) (64,16) (64,32)` -- the standard cubic-Bezier
    // point formula at `t=0.5` (independently hand-evaluated, not read
    // from this crate's own implementation) gives exactly `(44, 10)`, an
    // integer device pixel, no rounding ambiguity.
    assert!(
        is_stroke_colored(px(44, 10)),
        "the curve's own true t=0.5 point (44,10) must be stroke-colored: \
         got {:?}",
        px(44, 10)
    );

    // Every point below sits on (or immediately next to) an edge of this
    // shape's own *bounding rectangle* the pre-fix `PathKind::Rect`
    // fallback would have stroked in full (all four edges, since a real
    // stroke color is authored) -- but the true curve, which leaves
    // `(0,0)` tangent to the top edge and only reaches the right/bottom
    // edges very close to `(64,32)`, passes nowhere near any of them.
    // Each must now be plain white, proving this shape is no longer
    // rendering as a rectangle outline.
    assert_eq!(
        px(1, 28),
        WHITE,
        "left edge (x=0..~2, full 4px-stroke width) far down the box \
         (y=28) -- a Rect fallback's own left edge would paint this; the \
         true curve stays near y<1 for any x this close to 0"
    );
    assert_eq!(
        px(5, 31),
        WHITE,
        "bottom edge (y=30..32) near the box's own left side (x=5) -- a \
         Rect fallback's own bottom edge would paint this; the true curve \
         only reaches y>=30 for x>=58 or so (t>=0.75)"
    );
    assert_eq!(
        px(63, 5),
        WHITE,
        "right edge (x=62..64) near the box's own top (y=5) -- a Rect \
         fallback's own right edge would paint this; the true curve only \
         reaches x>=62 for y>=25 or so (t>=0.85)"
    );
}
