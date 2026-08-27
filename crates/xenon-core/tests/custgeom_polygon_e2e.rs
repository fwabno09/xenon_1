//! `a:custGeom` straight-line outlines, end-to-end: a shape whose custom
//! geometry is a single `moveTo`/`lnTo`(/`close`) path must paint as that
//! actual polygon, not its bounding-box rectangle (`xenon_core::
//! shape_kind`'s previous blanket "`custGeom` resolves to
//! `PathKind::Rect`" fallback).
//!
//! Real-world driver: `Test_Examples/pptx/
//! poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide1's
//! layout (`slideLayout49.xml`) carries three such freeform wedges
//! ("Freeform 6"/"Freeform 7"/"Freeform 10") -- straight-line-only
//! custom paths (one of them, Freeform 7, authored *unclosed*, relying
//! on the fill's implicit close) that painted as stacked full-width
//! rectangles under the bounding-box fallback. The synthetic fixture
//! here reproduces both patterns (closed triangle + unclosed wedge)
//! against solid direct fills so the polygon outline itself is the only
//! thing under test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{
    render_slide_png_with_theme, resolve_slide_scene_with_theme, slide_part_names,
};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_raster::scene::PathKind;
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

/// Same minimal stored-zip builder as `render_e2e.rs`'s own -- standalone
/// integration-test files each carry their own copy (no shared test
/// helper module exists in this suite).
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

/// One 1828800x914400-EMU (192x96 px) slide, two `a:custGeom` shapes with
/// direct `srgbClr` fills (no theme dependence in the geometry under
/// test):
///
/// - id=2 "Closed Triangle", left half (x px [0,96)): path `w=100 h=100`,
///   `moveTo(0,0) lnTo(100,0) lnTo(50,100) close` -- a downward-pointing
///   red triangle.
/// - id=3 "Unclosed Wedge", right half (x px [96,192)): path `w=100
///   h=100`, `moveTo(0,0) lnTo(100,0) lnTo(100,100) lnTo(2,0)` with NO
///   `a:close` (the aascu layout's "Freeform 7" pattern) -- a blue wedge
///   filling the region right of the `(2,0)`-`(100,100)` diagonal,
///   relying on the fill's implicit close.
fn build_custgeom_package() -> Vec<u8> {
    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Closed Triangle"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:custGeom>
          <a:avLst/>
          <a:gdLst/>
          <a:ahLst/>
          <a:cxnLst/>
          <a:rect l="0" t="0" r="0" b="0"/>
          <a:pathLst>
            <a:path w="100" h="100">
              <a:moveTo><a:pt x="0" y="0"/></a:moveTo>
              <a:lnTo><a:pt x="100" y="0"/></a:lnTo>
              <a:lnTo><a:pt x="50" y="100"/></a:lnTo>
              <a:close/>
            </a:path>
          </a:pathLst>
        </a:custGeom>
        <a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
      </p:spPr>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="Unclosed Wedge"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="914400" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:custGeom>
          <a:avLst/>
          <a:gdLst/>
          <a:ahLst/>
          <a:cxnLst/>
          <a:rect l="0" t="0" r="0" b="0"/>
          <a:pathLst>
            <a:path w="100" h="100">
              <a:moveTo><a:pt x="0" y="0"/></a:moveTo>
              <a:lnTo><a:pt x="100" y="0"/></a:lnTo>
              <a:lnTo><a:pt x="100" y="100"/></a:lnTo>
              <a:lnTo><a:pt x="2" y="0"/></a:lnTo>
            </a:path>
          </a:pathLst>
        </a:custGeom>
        <a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;

    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", SLIDE_XML),
    ])
}

fn px_at(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// The kinds table must resolve a real polygon for both shapes -- the
/// closed triangle dedupes to its 3 distinct vertices, the unclosed
/// wedge keeps all 4 authored points (implicit close, no fabricated
/// return vertex).
#[test]
fn custgeom_straight_line_paths_resolve_to_custom_polygons() {
    let bytes = build_custgeom_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];
    let triangle_id = ObjectId::derive_shape(slide_name, 2);
    let wedge_id = ObjectId::derive_shape(slide_name, 3);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    let kind_of = |id: ObjectId| {
        with_fills
            .kinds
            .iter()
            .find(|(kid, _)| *kid == id)
            .map(|&(_, k)| k)
    };
    // Both freeforms declare a single `<a:path>` with a single `a:moveTo`,
    // so each must resolve to exactly ONE contour spanning every vertex --
    // multi-sub-path support must not have split a plain freeform.
    let one_contour = |id: ObjectId, what: &str| -> u32 {
        let Some(kind) = kind_of(id) else {
            panic!("{what}'s custGeom must resolve to a PathKind");
        };
        let Some(contours) = kind.custom_polygon_contours(&with_fills.custom_paths) else {
            panic!("{what}'s custGeom must resolve to PathKind::CustomPolygon, got {kind:?}");
        };
        assert_eq!(
            contours.len(),
            1,
            "{what} authors one sub-path with one moveTo"
        );
        assert!(contours[0].stroke, "{what} declares no stroke=\"0\"");
        assert_eq!(
            contours[0].fill,
            xenon_raster::scene::PathFillMode::Norm,
            "{what} declares no fill= attribute, so it fills normally"
        );
        contours[0].len
    };
    assert_eq!(
        one_contour(triangle_id, "the closed triangle"),
        3,
        "closed triangle: moveTo + 2 lnTo + close (the final close adds \
         no vertex)"
    );
    assert_eq!(
        one_contour(wedge_id, "the unclosed wedge"),
        4,
        "unclosed wedge: all 4 authored vertices, implicitly closed"
    );
}

/// End-to-end pixels: interior points of each polygon paint the shape's
/// own fill; bounding-box corners OUTSIDE the polygon stay white (the
/// exact pixels the old rect fallback wrongly painted).
#[test]
fn custgeom_polygons_paint_their_true_outline_not_their_bounding_box() {
    let bytes = build_custgeom_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (192, 96));

    // Triangle (left half): interior near the top-center is red.
    assert_eq!(
        px_at(&pixels, w, 48, 20),
        [0xFF, 0x00, 0x00, 0xFF],
        "triangle interior must paint the shape's own red fill"
    );
    // Bottom-left bounding-box corner region: OUTSIDE the triangle.
    assert_eq!(
        px_at(&pixels, w, 2, 90),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "bounding-box corner outside the triangle must stay white -- a \
         rect fallback would wrongly paint it red"
    );

    // Wedge (right half): interior right of the diagonal is blue.
    assert_eq!(
        px_at(&pixels, w, 172, 57),
        [0x00, 0x00, 0xFF, 0xFF],
        "wedge interior (right of its own diagonal) must paint blue -- \
         the unclosed path fills via its implicit close"
    );
    // Left of the diagonal, inside the bounding box: outside the wedge.
    assert_eq!(
        px_at(&pixels, w, 105, 76),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "bounding-box region left of the wedge's own diagonal must stay \
         white -- a rect fallback would wrongly paint it blue"
    );
}
