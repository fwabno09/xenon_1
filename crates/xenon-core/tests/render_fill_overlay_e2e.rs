//! `a:effectLst/a:fillOverlay/a:gradFill` over a shape's own direct
//! `a:blipFill`, end-to-end: the overlay gradient must actually reach
//! the painted pixels instead of being silently dropped.
//!
//! Real-world driver: `Test_Examples/pptx/
//! poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide1's
//! layout ("Freeform 10"): a full-width band filled with a NEAR-WHITE
//! 16x16 paper texture (`a:blipFill` tiling `image1.jpeg` at
//! `alphaModFix 50%`) whose visible teal comes entirely from an
//! `a:fillOverlay blend="mult"` linear `a:gradFill` of accent1 shades.
//! Dropping the overlay paints the band near-white -- almost none of
//! PowerPoint's teal pixels recover -- so the engine's v1 approximation
//! resolves the overlay gradient into the shape's gradient slot and
//! paints IT (in place of the tile): multiplying a near-white tile into
//! a gradient is, to first order, the gradient itself. Disclosed scope:
//! the tile's own texture modulation is not painted, and the slice is
//! gated to shapes whose base fill is a direct `a:blipFill` (the exact
//! authoring pattern of the driving fixture).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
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

/// A tiny all-white 4x4 RGBA PNG -- the synthetic stand-in for the
/// fixture's near-white paper texture.
fn white_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 4, 4);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("header");
        writer
            .write_image_data(&[0xFFu8; 4 * 4 * 4])
            .expect("data");
    }
    out
}

/// Same minimal stored-zip builder as `render_e2e.rs`'s own.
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

/// One 914400x914400-EMU (96x96 px) slide. `with_overlay` toggles the
/// `a:effectLst/a:fillOverlay` on the shape:
///
/// - id=2, full-slide rect, `a:blipFill` stretching the white texture
///   PNG; when `with_overlay`, an `a:fillOverlay blend="mult"` linear
///   `a:gradFill` with both stops the same deterministic teal
///   (`006680`) so every overlay-painted pixel is exactly that color.
fn build_fill_overlay_package(with_overlay: bool, png_bytes: &[u8]) -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="914400" cy="914400"/>
</p:presentation>"#;

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;

    let overlay = if with_overlay {
        r#"<a:effectLst><a:fillOverlay blend="mult"><a:gradFill flip="none" rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="006680"/></a:gs><a:gs pos="100000"><a:srgbClr val="006680"/></a:gs></a:gsLst><a:lin ang="450000" scaled="1"/><a:tileRect/></a:gradFill></a:fillOverlay></a:effectLst>"#
    } else {
        ""
    };
    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Overlay Band"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>
        {overlay}
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        ("ppt/media/image1.png", png_bytes),
    ])
}

fn px_at(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// With the overlay authored, its gradient (uniform teal here) must
/// reach the pixels -- not the near-white texture underneath it.
#[test]
fn fill_overlay_gradient_paints_over_a_blip_filled_shape() {
    let png_bytes = white_png();
    let bytes = build_fill_overlay_package(true, &png_bytes);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (96, 96));
    assert_eq!(
        px_at(&pixels, w, 48, 48),
        [0x00, 0x66, 0x80, 0xFF],
        "the fillOverlay's own gradient must paint -- a dropped overlay \
         leaves the white texture (the aascu fixture's near-white band \
         instead of PowerPoint's teal)"
    );
}

/// Without the overlay, the shape's own blipFill keeps painting exactly
/// as before -- the new slice must not disturb plain picture fills.
#[test]
fn a_blip_fill_without_an_overlay_still_paints_the_image() {
    let png_bytes = white_png();
    let bytes = build_fill_overlay_package(false, &png_bytes);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, _h, pixels) = decode_png(&png);
    assert_eq!(
        px_at(&pixels, w, 48, 48),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "no overlay: the white texture image itself paints, unchanged"
    );
}
