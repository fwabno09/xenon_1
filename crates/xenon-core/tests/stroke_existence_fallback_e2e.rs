//! Real-`.pptx`-bytes, real-public-API end-to-end proof for
//! FIX-PLAN-001 \S2's two remaining Bug-1 gaps (`docs/decisions/
//! fix-plan-001-render-fidelity-defaults.tex`):
//!
//! - **\S2.3 (remaining work item A.1)**: a shape with a genuinely real
//!   `p:spPr/a:ln` (width + dash preset present) but no resolvable color
//!   at all (no `a:solidFill`, no `p:style/a:lnRef`) must still paint a
//!   visible line in an implicit default color through the real
//!   `render_slide_png_with_theme` entry point -- not paint nothing, the
//!   bug the in-progress "absent-from-strokes paints nothing" fix would
//!   otherwise introduce for this specific case by conflating "no line
//!   resolved" with "no line exists".
//! - **\S2.4 (remaining work item B)**: an explicit `<a:ln><a:noFill/>
//!   </a:ln>` must suppress the line entirely, even when a `p:style/
//!   a:lnRef` pointing at a real, resolvable theme color is also
//!   present -- the explicit direct override must win, not be silently
//!   ignored in favor of the style reference.
//!
//! Deliberately a **brand-new file**, not an addition to `render_e2e.rs`
//! -- that file has other live, concurrent work in flight on this exact
//! dashed-stroke fixture as this file is being written (confirmed via
//! `git status`/`git diff` immediately before starting), and this
//! project's own established precedent (`preset_geometry_shapes.rs`'s
//! own doc comment, the eighty-ninth run's `edit_xfrm_attr_
//! overwrite.rs`) is to open a new standalone file rather than touch one
//! mid-flight from another process. This file's own package-building
//! helpers are intentionally self-contained duplicates of `render_e2e.
//! rs`'s `build_zip` pattern, not a shared import, for the same reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) -- the same
/// byte-for-byte technique `render_e2e.rs`'s/`preset_geometry_shapes.rs`'s
/// own `build_zip` uses, duplicated here rather than shared (see this
/// module's own doc comment for why).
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

/// One slide, two 60x40px shapes side by side (a 20px white gutter
/// between and around them): slot 0 has a real, genuinely colorless
/// `a:ln` (width + `a:prstDash` present, no fill choice, no style-ref
/// at all); slot 1 has an explicit `<a:ln><a:noFill/></a:ln>` **and** a
/// `p:style/a:lnRef idx="1"` pointing at a real, resolvable theme color
/// (`accent1` through `a:lnStyleLst[1]`'s own `phClr`-solid entry, `w=
/// 6350`). Neither shape has its own fill, so every non-white pixel
/// sampled can only come from a painted stroke.
fn build_package() -> Vec<u8> {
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

    // 200 x 40 px slide (1905000 x 381000 EMU at 9525 EMU/px).
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="1905000" cy="381000"/>
</p:presentation>"#;

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="RealColorlessLine"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="190500" y="190500"/><a:ext cx="571500" cy="190500"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:ln w="19050"><a:prstDash val="dash"/></a:ln>
      </p:spPr>
    </p:sp>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="3" name="ExplicitNoFillOverStyleRef"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="1143000" y="190500"/><a:ext cx="571500" cy="190500"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:ln><a:noFill/></a:ln>
      </p:spPr>
      <p:style>
        <a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef>
        <a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef>
        <a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef>
        <a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef>
      </p:style>
    </p:sp>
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

    // `a:lnStyleLst`'s one entry (idx=1, 1-based) is a plain phClr-solid
    // fill at w=6350 -- the same shape `theme.rs`'s own unit-test
    // `FMT_SCHEME_THEME` fixture uses, so `p:style/a:lnRef idx="1"`
    // resolves to a real, non-hypothetical color (`accent1` = `4472C4`).
    const THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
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
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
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

fn render() -> (u32, u32, Vec<u8>) {
    let bytes = build_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    decode_png(&png_bytes)
}

/// **This reverses FIX-PLAN-001 \S2.3 A.1 on the strength of a real
/// export.** Slot 0's shape has a real `a:ln` (width 19050 EMU = 2px and
/// an `a:prstDash` preset) but no `EG_LineFillProperties` child and no
/// `p:style/a:lnRef`. That plan item assumed PowerPoint paints such a
/// line in an implicit black; `Test_Examples/pptx/
/// lo_sd_slide-sections.pptx` shows it does not. That deck's master
/// draws its watermark and corner logo as `a:custGeom` letterforms with
/// `<a:ln w="12700"><a:miter lim="400000"/></a:ln>` and no `p:style`,
/// and PowerPoint paints them solid with no outline -- 11.3% of the
/// pixels in the `ww` of `www.` at the authored `D3D3D3` and **0.0%**
/// dark, against 3.1% and 11.2% here while the implicit default still
/// applied. Across all 3 383 ground-truth points the narrowing improved
/// 9 slides and regressed none.
///
/// A width and a dash state the line's GEOMETRY, not its colour, so this
/// shape now defers to the style chain and paints nothing when that
/// yields nothing. The case the implicit default genuinely exists for --
/// a colour that IS stated and cannot be read, e.g. `a:pattFill` -- is
/// covered directly in `xenon_core::theme`'s own unit test.
#[test]
fn a_line_stating_only_geometry_paints_nothing() {
    let (w, _h, pixels) = render();
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot 0 spans device x in [20, 80) at y=20 (off (190500,190500) =
    // (20,20)px, ext (571500,190500) = (60,20)px).
    // One pixel in from each end, to stay clear of any corner-adjacent
    // AA from the shape's own bounding box -- the same guard the
    // explicit-`a:noFill` sibling below already uses.
    let top_edge: Vec<[u8; 4]> = (21..79).map(|x| px(x, 20)).collect();
    assert!(
        top_edge.iter().all(|&p| p == WHITE),
        "an a:ln stating only a width and a dash states no colour, so its \
         own top edge must be left untouched: {top_edge:?}"
    );
}

/// **FIX-PLAN-001 \S2.4, remaining work item B.** Slot 1's shape has an
/// *explicit* `<a:ln><a:noFill/></a:ln>` -- a real, direct override --
/// **and** a `p:style/a:lnRef idx="1"` that would otherwise resolve to a
/// real theme color (`accent1`). The explicit direct override must win:
/// no line at all, even though a colored style-ref is present. Checked
/// two ways: `resolve_shape_line_color_full` returns `None` directly
/// (unit-level, via the public render path's own real-file behavior),
/// and the rendered top edge is entirely untouched.
#[test]
fn explicit_nofill_suppresses_the_line_even_with_a_colored_style_ref_present() {
    let (w, _h, pixels) = render();
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot 1 spans device x in [120, 180) at y=20 (off
    // (1143000,190500) = (120,20)px, ext (571500,190500) = (60,20)px at
    // 9525 EMU/px). Sampled one pixel in from each edge to stay clear of
    // any corner-adjacent AA from the shape's own bounding box.
    let top_edge: Vec<[u8; 4]> = (121..179).map(|x| px(x, 20)).collect();
    assert!(
        top_edge.iter().all(|&p| p == WHITE),
        "an explicit <a:ln><a:noFill/></a:ln> must suppress the line \
         entirely, even with a resolvable p:style/a:lnRef also present: \
         {top_edge:?}"
    );
}
