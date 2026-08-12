//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! two new `prstGeom` presets, `rightArrow`/`leftArrow`
//! (`xenon_raster::scene::PathKind::RightArrow`/`LeftArrow`) — the
//! reported bug this round fixes: `Test_Examples/pptx/poi_pptx2svg.pptx`
//! slide1's two arrow shapes rendered as plain rectangles (the
//! `PathKind::Rect` fallback every unrecognized preset gets) instead of
//! arrows, because neither name was in `xenon_core::shape_kind`'s match
//! arms at all.
//!
//! Unlike every prior round's kinds, these two are painted from a real
//! per-shape `w`/`h` formula (`PathKind::arrow_points`), not a fixed
//! local-frame point list — see that method's own doc comment, and
//! `xenon_raster::scene`'s module doc comment (round-4 note), for the
//! full fetched-formula derivation (`presetShapeDefinitions.xml`'s real
//! `<a:avLst>`/`<a:gdLst>`/`<a:pathLst>` for both presets, `adj1=adj2=
//! 50000` the only reachable defaults). Deliberately uses a
//! **non-square** (40x20px, 2:1 landscape) box for every sample shape,
//! not the 20x20 square prior rounds' fixed-fraction kinds used — a
//! fixed local-frame point list would still pass a square-box test even
//! if it silently ignored the `ss = min(w, h)` aspect-ratio term this
//! pair's own formulas require, so only a non-square box actually
//! exercises that term.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `preset_geometry_shapes_round3.rs` (this project's own established
//! precedent, that file's own doc comment) — its own package-building
//! helpers are self-contained duplicates of that pattern, not a shared
//! import, for the same reason.
//!
//! Every device-pixel sample point below is hand-derived from the
//! formula this round's own `PathKind::arrow_points` doc comment states
//! (`ss = min(w, h)`, `k = ss/w`, shaft half-height `h/4` each side of
//! vertical-center, head spanning the full height at the shaft/head
//! seam): at `w=40, h=20`, `ss = min(40, 20) = 20`, `k = 20/40 = 0.5`,
//! so `rightArrow`'s shaft spans device x in `[0, 30)` (`w*(1-k) = 20`,
//! i.e. the seam sits at `x = w - ss/2 = 40 - 10 = 30`) at y in `[5, 15)`
//! (`h/4 = 5` to `3h/4 = 15`), with a full-height (`y` in `[0, 20)`)
//! triangular head over `x` in `[30, 40)` tapering to the tip at
//! `(40, 10)`; `leftArrow` is the exact horizontal mirror (shaft `x` in
//! `[10, 40)`, head over `x` in `[0, 10)` tapering to `(0, 10)`) — each
//! sample point below cites which of those regions it falls in and why,
//! with a >=1px margin from the nearest sloped edge so no sample could
//! land in the antialiasing band of this engine's default hairline
//! stroke.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) — the same
/// byte-for-byte technique `render_e2e.rs`'s/round1-3's own `build_zip`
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

/// One 40x20px (381000x190500 EMU) shape at `slot`'s left edge (each slot
/// is 60px wide, leaving a 20px white gutter after each 40px-wide shape
/// so corner/edge pixel sampling for one shape can never bleed into its
/// neighbor), declaring `prst_geom` verbatim (including its own
/// `<a:avLst/>`, so the engine's own unresolved-`adj` default path is
/// exercised the same way a real author's authored-but-unread `adj`
/// would be) and a direct `accent1` scheme-color fill.
fn shape_xml(id: u32, slot: u32, prst_geom: &str) -> String {
    let x = slot * 60 * 9525;
    format!(
        r#"<p:sp>
      <p:nvSpPr><p:cNvPr id="{id}" name="Shape{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="{x}" y="0"/><a:ext cx="381000" cy="190500"/></a:xfrm>
        {prst_geom}
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
    </p:sp>"#
    )
}

/// A minimal, complete package (content types, package rels,
/// presentation, one slide, slideLayout, slideMaster, theme) with one
/// slide holding three 40x20px shapes -- a `rect` control, then
/// `rightArrow`, then `leftArrow`, left to right.
fn build_preset_geometry_round4_package() -> Vec<u8> {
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

    // 180 x 20 px slide -- three 60px-wide slots.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1714500" cy="190500"/>
</p:presentation>"#;

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    {}
    {}
    {}
  </p:spTree></p:cSld>
</p:sld>"#,
        shape_xml(2, 0, r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#),
        shape_xml(
            3,
            1,
            r#"<a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            4,
            2,
            r#"<a:prstGeom prst="leftArrow"><a:avLst/></a:prstGeom>"#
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
/// entry point a real caller, the `xenon` CLI included, would use) on a
/// real, if hand-built, `.pptx` byte package renders `rightArrow`/
/// `leftArrow` as their own genuine arrow shapes, not the pre-fix
/// `PathKind::Rect` fallback -- every "outside the arrow" sample point
/// below sits *inside* that shape's own 40x20 bounding box, so a
/// regression back to `Rect` would flip it from white to red.
#[test]
fn real_pptx_bytes_render_right_and_left_arrow_as_their_own_pointed_shape() {
    let bytes = build_preset_geometry_round4_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (180, 20),
        "the declared 180x20px slide size"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot `n` occupies local device coordinates x in [n*60, n*60+40), y in
    // [0, 20) -- `local` below adds the slot's own x offset.
    let local = |slot: u32, x: u32, y: u32| px(slot * 60 + x, y);

    // Slot 0: rect control -- unchanged from prior rounds' own control,
    // re-proven here since this is a standalone package with its own
    // (non-square) box size.
    assert_eq!(local(0, 2, 2), RED, "rect control: near top-left filled");
    assert_eq!(local(0, 20, 10), RED, "rect control: center filled");

    // Slot 1: rightArrow. At w=40,h=20: ss=min(40,20)=20, k=ss/w=0.5 --
    // shaft spans x in [0,30) at y in [5,15), full-height (y in [0,20))
    // triangular head spans x in [30,40) tapering to the tip (40,10).
    assert_eq!(
        local(1, 0, 0),
        WHITE,
        "rightArrow: box top-left corner sits above the shaft (y=0 < y1=5)"
    );
    assert_eq!(
        local(1, 0, 19),
        WHITE,
        "rightArrow: box bottom-left corner sits below the shaft (y=19 >= y2=15)"
    );
    assert_eq!(
        local(1, 5, 2),
        WHITE,
        "rightArrow: within the shaft's own x-range but 3px above its y1=5 top edge"
    );
    assert_eq!(
        local(1, 5, 18),
        WHITE,
        "rightArrow: within the shaft's own x-range but 3px below its y2=15 bottom edge \
         -- a plain Rect fallback would fill this (and the three points above)"
    );
    assert_eq!(
        local(1, 15, 10),
        RED,
        "rightArrow: shaft interior (x=15 < x1=30, y=10 in [5,15))"
    );
    assert_eq!(
        local(1, 38, 10),
        RED,
        "rightArrow: head interior on the tip's own row (y=10=vc is the head's \
         widest row at every x in [30,40), 2px from the tip itself)"
    );
    assert_eq!(
        local(1, 39, 1),
        WHITE,
        "rightArrow: at x=39 (1px from the tip) the head's own top boundary is \
         y = x-30 = 9 -- y=1 sits 8px above it, well outside the narrowed tip"
    );

    // Slot 2: leftArrow -- the exact horizontal mirror: shaft x in
    // [10,40) at y in [5,15), full-height head over x in [0,10) tapering
    // to the tip (0,10).
    assert_eq!(
        local(2, 39, 0),
        WHITE,
        "leftArrow: box top-right corner sits above the shaft (y=0 < y1=5)"
    );
    assert_eq!(
        local(2, 39, 19),
        WHITE,
        "leftArrow: box bottom-right corner sits below the shaft (y=19 >= y2=15)"
    );
    assert_eq!(
        local(2, 35, 2),
        WHITE,
        "leftArrow: within the shaft's own x-range but 3px above its y1=5 top edge"
    );
    assert_eq!(
        local(2, 35, 18),
        WHITE,
        "leftArrow: within the shaft's own x-range but 3px below its y2=15 bottom \
         edge -- a plain Rect fallback would fill this (and the three points above)"
    );
    assert_eq!(
        local(2, 25, 10),
        RED,
        "leftArrow: shaft interior (x=25 >= x2=10, y=10 in [5,15))"
    );
    assert_eq!(
        local(2, 2, 10),
        RED,
        "leftArrow: head interior on the tip's own row (y=10=vc is the head's \
         widest row at every x in [0,10), 2px from the tip itself)"
    );
    assert_eq!(
        local(2, 1, 1),
        WHITE,
        "leftArrow: at x=1 (1px from the tip) the head's own top boundary is \
         y = 10-x = 9 -- y=1 sits 8px above it, well outside the narrowed tip"
    );
}
