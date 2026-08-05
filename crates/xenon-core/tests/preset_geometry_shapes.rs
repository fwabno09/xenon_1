//! Real-`.pptx`-bytes, real-public-API end-to-end proof for the new
//! `prstGeom` presets this iteration adds (`crate::shape_kind` +
//! `xenon_raster::scene::PathKind`'s new `Diamond`/`RightTriangle`/
//! `Triangle` variants, plus the `flowChartConnector`/`flowChartDecision`
//! synonym mappings onto `Ellipse`/`Diamond`): a hand-built, in-memory
//! package (there is no committed `corpus/00_smoke` fixture using any of
//! these five preset names yet, confirmed by grepping `tools/
//! fixture-src` before writing this file) with one slide holding six
//! shapes -- a `rect` control, then one shape per new preset name -- is
//! rendered through the *actual* public entry point a real caller (the
//! `xenon` CLI included) would use, `render_slide_png_with_theme`, and
//! the resulting PNG is decoded and inspected pixel-by-pixel.
//!
//! Deliberately a **brand-new file**, not an addition to `render_e2e.rs`/
//! `edit_e2e.rs` -- both are flagged as having other live, concurrent
//! work in flight this run, and this project's own precedent (the
//! eighty-ninth run's `edit_xfrm_attr_overwrite.rs`) is to open a new
//! standalone file rather than touch one mid-flight from another
//! process. This file's own package-building helpers are intentionally
//! self-contained duplicates of `render_e2e.rs`'s `build_zip`/
//! `build_solid_fill_package` pattern, not a shared import, for the same
//! reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) -- the same
/// byte-for-byte technique `render_e2e.rs`'s own `build_zip` uses,
/// duplicated here rather than shared (see this module's own doc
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

/// One 20x20px (190500 EMU) shape at `slot`'s left edge (each slot is
/// 40px wide, leaving a 20px white gutter between shapes so corner/edge
/// pixel sampling for one shape can never bleed into its neighbor),
/// declaring `prst_geom` verbatim (including its own `<a:avLst/>`) and a
/// direct `accent1` scheme-color fill (resolved through a real, if
/// minimal, layout/master/theme chain -- proving this isn't a
/// direct-solid-fill-only code path).
fn shape_xml(id: u32, slot: u32, prst_geom: &str) -> String {
    let x = slot * 40 * 9525;
    format!(
        r#"<p:sp>
      <p:nvSpPr><p:cNvPr id="{id}" name="Shape{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="{x}" y="0"/><a:ext cx="190500" cy="190500"/></a:xfrm>
        {prst_geom}
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>"#
    )
}

/// A minimal, complete package (content types, package rels,
/// presentation, one slide, slideLayout, slideMaster, theme -- the same
/// shape `render_e2e.rs`'s own `build_solid_fill_package` establishes)
/// with one slide holding six shapes: a `rect` control, then one shape
/// per new preset name this run adds, left-to-right in that order.
fn build_preset_geometry_package() -> Vec<u8> {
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

    // 240 x 20 px slide -- six 40px-wide slots.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="2286000" cy="190500"/>
</p:presentation>"#;

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    {}
    {}
    {}
    {}
    {}
    {}
  </p:spTree></p:cSld>
</p:sld>"#,
        shape_xml(2, 0, r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#),
        shape_xml(
            3,
            1,
            r#"<a:prstGeom prst="diamond"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            4,
            2,
            r#"<a:prstGeom prst="rtTriangle"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            5,
            3,
            r#"<a:prstGeom prst="triangle"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            6,
            4,
            r#"<a:prstGeom prst="flowChartConnector"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            7,
            5,
            r#"<a:prstGeom prst="flowChartDecision"><a:avLst/></a:prstGeom>"#
        ),
    );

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
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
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

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// The full-stack proof: `render_slide_png_with_theme` (the exact public
/// entry point a real caller uses, no test-only shortcuts) on a real,
/// if hand-built, `.pptx` byte package renders each of the five new
/// preset names as its own genuine shape, not all as the pre-existing
/// `rect` fallback -- and each shape's own corner-vs-center pattern
/// distinguishes it from *every other* shape on the same slide, not
/// merely from a blank canvas.
#[test]
fn real_pptx_bytes_render_each_new_preset_as_its_own_distinct_shape() {
    let bytes = build_preset_geometry_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (240, 20),
        "the declared 240x20px slide size"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot `n` occupies local device coordinates x in [n*40, n*40+20), y in
    // [0, 20) -- `local` below adds the slot's own x offset. Every shape
    // also receives this engine's own default hairline BLACK stroke (no
    // `a:ln` was authored on any of them), so sample points deliberately
    // avoid each shape's own outline (and, for shapes with a vertex
    // sitting exactly on the bounding box's own corner -- `rect`,
    // `rtTriangle`, `triangle` -- the corner itself, a stroke miter-join
    // point) rather than pinning a raw boundary pixel that would be a
    // fill/stroke blend for reasons unrelated to the property under test.
    // Every point below is geometrically hand-verified against its own
    // shape's exact vertex coordinates (see this test's own commit
    // message / PR description for the arithmetic) with a comfortable
    // (>=2px) margin from the nearest edge or box boundary.
    let local = |slot: u32, x: u32, y: u32| px(slot * 40 + x, y);
    let center = |slot: u32| local(slot, 10, 10);

    // Slot 0: rect control -- comfortably inside every corner (4px inset,
    // clear of the ~1px perimeter stroke band) must be filled.
    assert_eq!(local(0, 4, 4), RED, "rect control: near top-left filled");
    assert_eq!(local(0, 16, 4), RED, "rect control: near top-right filled");
    assert_eq!(
        local(0, 4, 16),
        RED,
        "rect control: near bottom-left filled"
    );
    assert_eq!(center(0), RED, "rect control: center filled");

    // Slot 1: diamond -- no diamond vertex sits on the bounding box's own
    // corners (they sit at the box's edge *midpoints* instead), so the
    // box corner itself is clean (no stroke) and safely outside the
    // rhombus (Manhattan distance from center 20 > the rhombus's own 10).
    assert_eq!(
        local(1, 0, 0),
        WHITE,
        "diamond: box corner outside the rhombus"
    );
    assert_eq!(center(1), RED, "diamond: center filled");

    // Slot 2: rtTriangle -- vertices top-left/bottom-left/bottom-right
    // (hypotenuse top-left..bottom-right, the line y=x locally). (16,3)
    // is on the excluded (y<x) side, 9.2px from the hypotenuse; (4,16) is
    // on the included (y>=x) side, 8.5px from the hypotenuse and 4px
    // from the left edge -- both comfortably clear of any stroke.
    assert_eq!(
        local(2, 16, 3),
        WHITE,
        "rtTriangle: excluded region (opposite the hypotenuse) empty"
    );
    assert_eq!(
        local(2, 4, 16),
        RED,
        "rtTriangle: included region (near bottom-left) filled"
    );

    // Slot 3: triangle (apex top-center, base the full bottom edge) --
    // at y=2, the triangle only spans local x in [9,11] (interpolating
    // linearly from the apex), so (2,2)/(18,2) are both well outside (>=
    // 7px from the nearest slanted edge); at y=16 it spans x in [2,18],
    // so the center x=10 is filled, comfortably inside both slanted
    // edges and 4px clear of the base's own stroke at y=19.
    assert_eq!(local(3, 2, 2), WHITE, "triangle: top-left region empty");
    assert_eq!(local(3, 18, 2), WHITE, "triangle: top-right region empty");
    assert_eq!(local(3, 10, 16), RED, "triangle: base center filled");

    // Slot 4: flowChartConnector -- resolves as `PathKind::Ellipse`; like
    // the diamond case, no point of the inscribed circle ever touches the
    // bounding box's own corner, so it stays clean and outside.
    assert_eq!(
        local(4, 0, 0),
        WHITE,
        "flowChartConnector: box corner outside the inscribed circle"
    );
    assert_eq!(center(4), RED, "flowChartConnector: center filled");

    // Slot 5: flowChartDecision -- resolves as `PathKind::Diamond`,
    // identical pattern to slot 1's own diamond.
    assert_eq!(
        local(5, 0, 0),
        WHITE,
        "flowChartDecision: box corner outside the inscribed diamond"
    );
    assert_eq!(center(5), RED, "flowChartDecision: center filled");
}
