//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! four new `prstGeom` presets (`crate::shape_kind` +
//! `xenon_raster::scene::PathKind`'s new `FlowChartInputOutput`/
//! `FlowChartManualOperation`/`FlowChartPreparation`/`FlowChartManualInput`
//! variants) plus the two new `flowChartOr`/`flowChartSummingJunction`
//! synonym mappings onto the pre-existing `Ellipse` geometry: a hand-built,
//! in-memory package (there is no committed `corpus/00_smoke` fixture
//! using any of these six preset names yet, confirmed by grepping the
//! repo before writing this file) with one slide holding seven shapes --
//! a `rect` control, then one shape per new preset name -- is rendered
//! through the *actual* public entry point a real caller (the `xenon`
//! CLI included) would use, `render_slide_png_with_theme`, and the
//! resulting PNG is decoded and inspected pixel-by-pixel.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `preset_geometry_shapes.rs` (round 1's own file) or `render_e2e.rs`/
//! `edit_e2e.rs` (both flagged as having other live, concurrent work in
//! flight this run) -- this project's own precedent (round 1's own doc
//! comment, citing the eighty-ninth run's `edit_xfrm_attr_overwrite.rs`)
//! is to open a new standalone file per addition round rather than touch
//! one mid-flight from another process. This file's own package-building
//! helpers are intentionally self-contained duplicates of
//! `render_e2e.rs`'s `build_zip`/`build_solid_fill_package` pattern (via
//! round 1's own file), not a shared import, for the same reason.
//!
//! Every device-pixel sample point below is hand-derived from each
//! shape's own *verified* vertex coordinates (see
//! `xenon_raster::scene::PathKind`'s own doc comment for the source of
//! each preset's vertices) on a 20x20px box, cross-checked with a
//! cross-product side test against a known-interior point (the box's own
//! geometric center, always interior for these convex shapes) --
//! documented inline per assertion -- with a comfortable (>=3px) margin
//! from the nearest edge, so no sample point could plausibly land in the
//! ~1px hairline default stroke's own antialiasing band.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) -- the same
/// byte-for-byte technique `render_e2e.rs`'s/round1's own `build_zip`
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
/// presentation, one slide, slideLayout, slideMaster, theme) with one
/// slide holding seven shapes: a `rect` control, then one shape per new
/// preset name this round adds, left-to-right in that order.
fn build_preset_geometry_round2_package() -> Vec<u8> {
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

    // 280 x 20 px slide -- seven 40px-wide slots.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="2667000" cy="190500"/>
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
    {}
  </p:spTree></p:cSld>
</p:sld>"#,
        shape_xml(2, 0, r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#),
        shape_xml(
            3,
            1,
            r#"<a:prstGeom prst="flowChartInputOutput"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            4,
            2,
            r#"<a:prstGeom prst="flowChartManualOperation"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            5,
            3,
            r#"<a:prstGeom prst="flowChartPreparation"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            6,
            4,
            r#"<a:prstGeom prst="flowChartManualInput"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            7,
            5,
            r#"<a:prstGeom prst="flowChartOr"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            8,
            6,
            r#"<a:prstGeom prst="flowChartSummingJunction"><a:avLst/></a:prstGeom>"#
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
/// entry point a real caller uses, no test-only shortcuts) on a real, if
/// hand-built, `.pptx` byte package renders each of this round's six new
/// preset names as its own genuine shape (four new distinct polygons plus
/// two more aliases onto the pre-existing inscribed-ellipse geometry),
/// not all as the pre-existing `rect` fallback -- and each new-polygon
/// shape's own corner-vs-center pattern distinguishes it from a plain
/// rectangle specifically (not just from a blank canvas): every "outside
/// the polygon" sample point below sits *inside* that shape's own
/// bounding box, so a regression back to the old `PathKind::Rect`
/// fallback would flip it from white to red.
#[test]
fn real_pptx_bytes_render_each_round2_preset_as_its_own_distinct_shape() {
    let bytes = build_preset_geometry_round2_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (280, 20),
        "the declared 280x20px slide size"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot `n` occupies local device coordinates x in [n*40, n*40+20), y in
    // [0, 20) -- `local` below adds the slot's own x offset. Every shape
    // also receives this engine's own default hairline BLACK stroke (no
    // `a:ln` was authored on any of them), so sample points deliberately
    // avoid each shape's own outline, keeping a >=3px margin from the
    // nearest edge (see this test's own doc comment for the derivation
    // method).
    let local = |slot: u32, x: u32, y: u32| px(slot * 40 + x, y);
    let center = |slot: u32| local(slot, 10, 10);

    // Slot 0: rect control -- comfortably inside every corner must be
    // filled (unchanged from round 1's own control, re-proven here since
    // this is a standalone package).
    assert_eq!(local(0, 4, 4), RED, "rect control: near top-left filled");
    assert_eq!(center(0), RED, "rect control: center filled");

    // Slot 1: flowChartInputOutput -- vertices (device px, on this 20x20
    // box) bottom-left(0,20), top-left(4,0), top-right(20,0),
    // bottom-right(16,20) (verified path-space source: see
    // `PathKind::FlowChartInputOutput`'s own doc comment). The box's own
    // top-left corner (0,0) is ~3.9px from the shape's own slanted left
    // edge, on the excluded side; the box's own bottom-right corner
    // (20,20) is symmetrically ~3.9px outside the slanted right edge.
    assert_eq!(
        local(1, 0, 0),
        WHITE,
        "flowChartInputOutput: box top-left corner outside the slanted left edge"
    );
    assert_eq!(
        local(1, 19, 19),
        WHITE,
        "flowChartInputOutput: box bottom-right corner outside the slanted right edge"
    );
    assert_eq!(center(1), RED, "flowChartInputOutput: center filled");

    // Slot 2: flowChartManualOperation -- vertices top-left(0,0),
    // top-right(20,0), bottom-right(16,20), bottom-left(4,20) -- the
    // mirror-image inset from slot 1's, on the *bottom* edge instead of
    // the top. Both bottom box corners sit outside the narrower bottom
    // edge (~3.9px margin each, same derivation as slot 1's).
    assert_eq!(
        local(2, 0, 19),
        WHITE,
        "flowChartManualOperation: box bottom-left corner outside the narrower bottom edge"
    );
    assert_eq!(
        local(2, 19, 19),
        WHITE,
        "flowChartManualOperation: box bottom-right corner outside the narrower bottom edge"
    );
    assert_eq!(center(2), RED, "flowChartManualOperation: center filled");

    // Slot 3: flowChartPreparation -- elongated hexagon, vertices
    // left-middle(0,10), upper-left(4,0), upper-right(16,0),
    // right-middle(20,10), lower-right(16,20), lower-left(4,20). None of
    // the hexagon's own vertices sit on the box's own corners (each is
    // diagonally cut), so all four box corners are outside (~3.7px
    // margin each); only two are checked here (top-left/top-right) to
    // also prove the shape isn't accidentally left/right-mirror-flipped.
    assert_eq!(
        local(3, 0, 0),
        WHITE,
        "flowChartPreparation: box top-left corner outside the cut hexagon corner"
    );
    assert_eq!(
        local(3, 19, 0),
        WHITE,
        "flowChartPreparation: box top-right corner outside the cut hexagon corner"
    );
    assert_eq!(center(3), RED, "flowChartPreparation: center filled");

    // Slot 4: flowChartManualInput -- vertices (0,4) (left edge, 20% down
    // from the top), top-right(20,0), bottom-right(20,20),
    // bottom-left(0,20): the top-left area above the diagonal from (0,4)
    // to (20,0) is cut away. The box's own top-left corner (0,0) is
    // ~3.9px above that diagonal, on the excluded side.
    assert_eq!(
        local(4, 0, 0),
        WHITE,
        "flowChartManualInput: box top-left corner above the sloped top edge"
    );
    assert_eq!(center(4), RED, "flowChartManualInput: center filled");

    // Slot 5: flowChartOr -- resolves as `PathKind::Ellipse` (its own
    // filled region is the identical inscribed-circle arc geometry;
    // verified against a real presetShapeDefinitions.xml copy this
    // round). Same pattern as round 1's own flowChartConnector case: no
    // point of the inscribed circle ever touches the bounding box's own
    // corner.
    assert_eq!(
        local(5, 0, 0),
        WHITE,
        "flowChartOr: box corner outside the inscribed circle"
    );
    assert_eq!(center(5), RED, "flowChartOr: center filled");

    // Slot 6: flowChartSummingJunction -- also resolves as
    // `PathKind::Ellipse`, identical pattern to slot 5's.
    assert_eq!(
        local(6, 0, 0),
        WHITE,
        "flowChartSummingJunction: box corner outside the inscribed circle"
    );
    assert_eq!(center(6), RED, "flowChartSummingJunction: center filled");
}
