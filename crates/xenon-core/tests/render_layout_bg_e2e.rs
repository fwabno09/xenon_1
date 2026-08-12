//! RD-BG-1's slideLayout-tier sibling, end-to-end: a slideLayout's own
//! top-level `p:spTree` non-placeholder shapes composite as a background
//! layer -- above the slideMaster's own background shapes, underneath the
//! slide's own shapes -- gated ONLY on the *slide's* own
//! `showMasterSp` attribute (`xenon_core::theme::show_master_sp`).
//!
//! The layout's own `showMasterSp="0"` gates the MASTER's shapes only,
//! never the layout's own -- exactly what real PowerPoint's export shows
//! for the fixture that exposed this gap
//! (`Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`:
//! slide1's layout, `slideLayout49.xml` "Title Slide", sets
//! `showMasterSp="0"` yet its own decorative wedge group still paints in
//! PowerPoint; Xenon previously painted a white void below row ~505
//! because layout-level shapes were never composited at all --
//! `layout_tree` was used only as a placeholder-inheritance source).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{
    render_slide_png_with_theme, resolve_slide_scene_with_theme, slide_part_names,
};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

/// Decode PNG bytes to `(width, height, rgba8_pixels)` -- test-side
/// verification of engine-produced bytes, same helper shape as
/// `render_e2e.rs`'s own.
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

/// A minimal, complete package for the layout-background-shape gap,
/// three tiers deep with deliberately overlapping full-height rects so
/// one render proves the whole z-order:
///
/// - slideMaster: a non-placeholder **accent2 (`ED7D31`) rect covering
///   the whole slide** (every pixel has master ink under it), plus a
///   placeholder (`p:ph type="title"`, accent3 yellow) that must NOT
///   composite (that exclusion is placeholder *inheritance*'s job).
/// - slideLayout: a non-placeholder **accent4 (`FFC000`) rect covering
///   x in [64px, 160px)** (EMU 609600 + 914400), plus its own accent3
///   placeholder that must NOT composite either.
/// - slide: an **accent1 (`FF0000`) rect covering x in [0, 96px)**.
///
/// Slide size 1828800x914400 EMU / 9525 = 192x96 px, so at y=48:
/// x=20 -> slide over master; x=70 -> slide over layout over master;
/// x=110 -> layout over master; x=170 -> master alone.
///
/// `slide_show_attr`/`layout_show_attr`, when `Some`, are written
/// verbatim as `@showMasterSp` on `p:sld`/`p:sldLayout` respectively;
/// `None` omits the attribute (ECMA's own "show" default).
fn build_layout_background_shape_package(
    slide_show_attr: Option<&str>,
    layout_show_attr: Option<&str>,
) -> Vec<u8> {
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

    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1828800" cy="914400"/>
</p:presentation>"#;

    let slide_attr = slide_show_attr
        .map(|v| format!(" showMasterSp=\"{v}\""))
        .unwrap_or_default();
    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{slide_attr}>
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Slide Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
    );

    const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    let layout_attr = layout_show_attr
        .map(|v| format!(" showMasterSp=\"{v}\""))
        .unwrap_or_default();
    let layout_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{layout_attr}>
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="5" name="Layout Background Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="609600" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent4"/></a:solidFill>
      </p:spPr>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="6" name="Layout Title Placeholder"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="500000" cy="500000"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
</p:sldLayout>"#
    );

    const LAYOUT_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    const MASTER_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="Master Background Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent2"/></a:solidFill>
      </p:spPr>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="4" name="Title Placeholder"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="500000" cy="500000"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
      </p:spPr>
    </p:sp>
  </p:spTree></p:cSld>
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
      <a:accent3><a:srgbClr val="FFFF00"/></a:accent3>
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
        ("ppt/slideLayouts/slideLayout1.xml", layout_xml.as_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
        ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
        ("ppt/theme/theme1.xml", THEME_XML),
    ])
}

fn px_at(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// The positive case: both `showMasterSp` attributes absent (ECMA default
/// = show) means the layout's own non-placeholder rect composites above
/// the master's and beneath the slide's own -- proven at the
/// resolved-structure level (shape count/order/per-tier fills; neither
/// tier's placeholder adds a shape) and by real painted pixels through
/// the unmodified production entry point.
#[test]
fn layout_background_shapes_composite_between_master_and_slide_shapes() {
    let bytes = build_layout_background_shape_package(None, None);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let slide_name = &names[0];
    let slide_shape_id = ObjectId::derive_shape(slide_name, 2);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        3,
        "slide rect + master bg rect + layout bg rect -- neither tier's \
         placeholder may add a fourth"
    );
    assert_eq!(
        with_fills.scene.shapes[2].id, slide_shape_id,
        "the slide's own shape must paint last (on top)"
    );
    let master_bg_id = with_fills.scene.shapes[0].id;
    let layout_bg_id = with_fills.scene.shapes[1].id;
    assert_ne!(master_bg_id, slide_shape_id);
    assert_ne!(layout_bg_id, slide_shape_id);
    assert_ne!(master_bg_id, layout_bg_id);

    assert_eq!(with_fills.fills.len(), 3);
    let fill_of = |id: ObjectId| {
        with_fills
            .fills
            .iter()
            .find(|(fid, _)| *fid == id)
            .map(|(_, c)| (c.r, c.g, c.b))
            .expect("fill resolves")
    };
    assert_eq!(
        fill_of(master_bg_id),
        (0xED, 0x7D, 0x31),
        "scene.shapes[0] (furthest back) must be the MASTER's own accent2 \
         rect"
    );
    assert_eq!(
        fill_of(layout_bg_id),
        (0xFF, 0xC0, 0x00),
        "scene.shapes[1] (between master and slide) must be the LAYOUT's \
         own accent4 rect"
    );

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, h, pixels) = decode_png(&png);
    assert_eq!((w, h), (192, 96));
    assert_eq!(
        px_at(&pixels, w, 110, 48),
        [0xFF, 0xC0, 0x00, 0xFF],
        "x=110: only layout (over master) reaches this pixel -- it must \
         be the layout's own accent4, not white (the pre-fix void) and \
         not the master's accent2"
    );
    assert_eq!(
        px_at(&pixels, w, 170, 48),
        [0xED, 0x7D, 0x31, 0xFF],
        "x=170: only the master's own background rect reaches this pixel"
    );
    assert_eq!(
        px_at(&pixels, w, 20, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "x=20: the slide's own rect must still win on top"
    );
}

/// Paint-order pin, all three tiers overlapping at one pixel: at x=70 the
/// slide's own rect must beat BOTH background tiers (slide over layout
/// over master), completing the pairwise z-order proof the positive test
/// above starts (x=110 already proves layout-over-master).
#[test]
fn background_tiers_paint_master_below_layout_below_slide() {
    let bytes = build_layout_background_shape_package(None, None);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, _h, pixels) = decode_png(&png);
    assert_eq!(
        px_at(&pixels, w, 70, 48),
        [0xFF, 0x00, 0x00, 0xFF],
        "x=70 is covered by all three tiers: the slide's own accent1 rect \
         must paint on top of both the layout's and the master's"
    );
    assert_eq!(
        px_at(&pixels, w, 110, 48),
        [0xFF, 0xC0, 0x00, 0xFF],
        "x=110 is covered by layout and master: the layout's own accent4 \
         must paint on top of the master's accent2"
    );
}

/// `p:sld/@showMasterSp="0"` (the slide's own opt-out) must suppress BOTH
/// inherited decoration tiers -- the master's shapes AND the layout's own
/// -- exactly PowerPoint's "Hide Background Graphics" semantics.
#[test]
fn slide_show_master_sp_zero_suppresses_master_and_layout_decorations() {
    let bytes = build_layout_background_shape_package(Some("0"), None);
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];
    let slide_shape_id = ObjectId::derive_shape(slide_name, 2);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        1,
        "showMasterSp=\"0\" on the slide suppresses master AND layout \
         background shapes -- only the slide's own shape remains"
    );
    assert_eq!(with_fills.scene.shapes[0].id, slide_shape_id);

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, _h, pixels) = decode_png(&png);
    assert_eq!(
        px_at(&pixels, w, 110, 48),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "layout tier suppressed: white default background, not accent4"
    );
    assert_eq!(
        px_at(&pixels, w, 170, 48),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "master tier suppressed: white default background, not accent2"
    );
    assert_eq!(px_at(&pixels, w, 20, 48), [0xFF, 0x00, 0x00, 0xFF]);
}

/// `p:sldLayout/@showMasterSp="0"` gates the MASTER's shapes only -- the
/// layout's OWN decorative shapes still composite (the aascu fixture's
/// exact real-world configuration: `slideLayout49.xml` hides the master's
/// shapes yet its own wedge group paints in PowerPoint's export).
#[test]
fn layout_show_master_sp_zero_suppresses_only_master_shapes() {
    let bytes = build_layout_background_shape_package(None, Some("0"));
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    let slide_name = &names[0];
    let slide_shape_id = ObjectId::derive_shape(slide_name, 2);

    let with_fills = resolve_slide_scene_with_theme(&bytes, slide_name).expect("resolves");
    assert_eq!(
        with_fills.scene.shapes.len(),
        2,
        "the master's rect is suppressed by the layout's own \
         showMasterSp=\"0\"; the layout's own rect must still composite"
    );
    assert_eq!(
        with_fills.scene.shapes[1].id, slide_shape_id,
        "slide's own shape still paints last"
    );
    let layout_bg_id = with_fills.scene.shapes[0].id;
    let layout_fill = with_fills
        .fills
        .iter()
        .find(|(fid, _)| *fid == layout_bg_id)
        .map(|(_, c)| (c.r, c.g, c.b))
        .expect("layout bg fill resolves");
    assert_eq!(
        layout_fill,
        (0xFF, 0xC0, 0x00),
        "the surviving background shape must be the LAYOUT's own accent4 \
         rect, not the master's accent2"
    );

    let png = render_slide_png_with_theme(&bytes, slide_name, SCALE_FX_ONE).expect("renders");
    let (w, _h, pixels) = decode_png(&png);
    assert_eq!(
        px_at(&pixels, w, 110, 48),
        [0xFF, 0xC0, 0x00, 0xFF],
        "the layout's own rect still paints"
    );
    assert_eq!(
        px_at(&pixels, w, 170, 48),
        [0xFF, 0xFF, 0xFF, 0xFF],
        "the master's rect is suppressed: white default background here"
    );
}
