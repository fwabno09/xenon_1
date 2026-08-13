//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! two new `prstGeom` presets, `snip1Rect`/`snip2SameRect`
//! (`xenon_raster::scene::PathKind::Snip1Rect`/`Snip2SameRect`) — App K
//! B.9's confirmed bug this round fixes: `Test_Examples/pptx/
//! lo_oox_curvedConnectors.pptx` slide1's "Rectangle: Top Corners Snipped
//! 1" shape (`prstGeom prst="snip2SameRect"`, `adj1=50000, adj2=0`)
//! rendered as a plain uncut rectangle (the `PathKind::Rect` fallback
//! every unrecognized preset gets) instead of a rectangle with its top
//! corners cut off, because the name was never in `xenon_core::
//! shape_kind`'s match arms at all — the identical failure mode
//! `preset_geometry_shapes_round4.rs`'s own `rightArrow`/`leftArrow` fix
//! (and round 5/6's `curvedConnector*` fix) already closed for other
//! presets.
//!
//! Unlike `curvedConnector*` (round 6, never filled), both these presets
//! paint normally — real per-shape `w`/`h` formulas
//! (`PathKind::snip_points`), not a fixed local-frame point list, routed
//! through the identical `fill_quad_polygon`/`stroke_quad_polygon`
//! primitives `rightArrow`/`leftArrow` already use. Deliberately uses a
//! **non-square** (40x20px, 2:1 landscape) box for every sample shape,
//! not a square one — a fixed local-frame point list would still pass a
//! square-box test even if it silently ignored the `ss = min(w, h)`
//! cross-dimension term both presets' own fetched formulas require, so
//! only a non-square box actually exercises that term (the same
//! discipline round 4's own doc comment already states for
//! `rightArrow`/`leftArrow`).
//!
//! Every device-pixel sample point below is hand-derived from the
//! formula `PathKind::snip_points`'s own doc comment states (`ss = min(w,
//! h)`, `a = adj.clamp(0, 50000)`): at `w=40, h=20`, `ss = min(40, 20) =
//! 20`.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `preset_geometry_shapes_round5.rs` (this project's own established
//! precedent, that file's own doc comment says the same about round 4) —
//! its own package-building helpers are self-contained duplicates of that
//! pattern, not a shared import, for the same reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) — the same
/// byte-for-byte technique `render_e2e.rs`'s/round1-5's own `build_zip`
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
/// neighbor), declaring `prst_geom` verbatim and a direct `accent1`
/// scheme-color fill — the identical helper shape round 4's own
/// `preset_geometry_shapes_round4.rs` uses, duplicated rather than
/// shared per this file's own doc comment.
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
/// `snip1Rect` (`adj=25000`, a non-default value proving the guide is
/// genuinely read), then `snip2SameRect` (`adj1=50000, adj2=0`, the real
/// confirmed-bug fixture's own exact authored values), left to right.
fn build_preset_geometry_round6_package() -> Vec<u8> {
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
            r#"<a:prstGeom prst="snip1Rect"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#
        ),
        shape_xml(
            4,
            2,
            r#"<a:prstGeom prst="snip2SameRect"><a:avLst><a:gd name="adj1" fmla="val 50000"/><a:gd name="adj2" fmla="val 0"/></a:avLst></a:prstGeom>"#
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
/// real, if hand-built, `.pptx` byte package renders `snip1Rect`/
/// `snip2SameRect` with their own genuinely cut corners, not the pre-fix
/// `PathKind::Rect` fallback -- every "outside the fill" sample point
/// below sits *inside* that shape's own 40x20 bounding box, so a
/// regression back to `Rect` would flip it from white to red.
#[test]
fn real_pptx_bytes_render_snip1rect_and_snip2samerect_with_cut_corners() {
    let bytes = build_preset_geometry_round6_package();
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

    // Slot 0: rect control -- unchanged, re-proven here since this is a
    // standalone package with its own (non-square) box size.
    assert_eq!(local(0, 2, 2), RED, "rect control: near top-left filled");
    assert_eq!(local(0, 38, 2), RED, "rect control: near top-right filled");
    assert_eq!(local(0, 20, 10), RED, "rect control: center filled");

    // Slot 1: snip1Rect, adj=25000 (non-default). At w=40,h=20:
    // ss=min(40,20)=20, a=25000, dx1=ss*a/100000=5, x1=w-dx1=35 -- the
    // top-right corner is cut by the diagonal from (35,0) to (40,5)
    // (line y=x-35 for x in [35,40]); every other corner is untouched.
    assert_eq!(
        local(1, 39, 1),
        WHITE,
        "snip1Rect: top-right corner cut -- (39,1) has y=1 < x-35=4, on \
         the cut side of the diagonal; a plain Rect fallback would fill \
         this"
    );
    assert_eq!(
        local(1, 39, 8),
        RED,
        "snip1Rect: (39,8) is past the cut triangle's own y=5 apex \
         (x-35=4 < y=8 at this x -- inside the fill side), and well \
         within the shape's own right edge -- proves the fill still \
         reaches the full right edge below the cut"
    );
    assert_eq!(local(1, 1, 1), RED, "snip1Rect: top-left corner untouched");
    assert_eq!(
        local(1, 1, 18),
        RED,
        "snip1Rect: bottom-left corner untouched"
    );
    assert_eq!(
        local(1, 38, 18),
        RED,
        "snip1Rect: bottom-right corner untouched -- only the top-right \
         corner is ever cut by this preset"
    );
    assert_eq!(local(1, 20, 10), RED, "snip1Rect: center filled");

    // Slot 2: snip2SameRect, adj1=50000 (max), adj2=0 (default) -- the
    // real confirmed-bug fixture's own exact authored values. At
    // w=40,h=20: ss=20, tx1=ss*0.5=10, tx2=30 (top corners each cut by a
    // diagonal of size 10); bx1=ss*0=0 (bottom corners not cut at all) --
    // the "house/home-plate" silhouette the bug report describes.
    assert_eq!(
        local(2, 2, 2),
        WHITE,
        "snip2SameRect: top-left corner cut -- (2,2) has x+y=4 < tx1=10, \
         on the cut side of the (10,0)-(0,10) diagonal; a plain Rect \
         fallback would fill this"
    );
    assert_eq!(
        local(2, 38, 2),
        WHITE,
        "snip2SameRect: top-right corner cut -- (38,2) has y=2 < x-30=8, \
         on the cut side of the (30,0)-(40,10) diagonal; a plain Rect \
         fallback would fill this"
    );
    assert_eq!(
        local(2, 2, 18),
        RED,
        "snip2SameRect: bottom-left corner NOT cut (adj2=0) -- the sharp \
         corner PowerPoint's own real render shows for this exact \
         adj1/adj2 pair"
    );
    assert_eq!(
        local(2, 38, 18),
        RED,
        "snip2SameRect: bottom-right corner NOT cut (adj2=0), same reason"
    );
    assert_eq!(local(2, 20, 10), RED, "snip2SameRect: center filled");
    assert_eq!(
        local(2, 20, 1),
        RED,
        "snip2SameRect: top-center (between the two top cuts, tx1=10 to \
         tx2=30) still filled -- the cuts are corner-local, not a full \
         tapered point"
    );
}
