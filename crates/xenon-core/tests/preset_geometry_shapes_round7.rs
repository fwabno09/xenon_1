//! Real-`.pptx`-bytes, real-public-API end-to-end proof for this round's
//! two new `prstGeom` presets, `flowChartMagneticDisk`/`smileyFace`
//! (`xenon_raster::scene::PathKind::FlowChartMagneticDisk`/`::SmileyFace`)
//! — the confirmed bug this round fixes: `Test_Examples/pptx/
//! lo_oox_ThemeShapesReference.pptx` slide 1 authors exactly three
//! presets (`flowChartMagneticDisk`, `smileyFace`, `rect`), and the first
//! two were never in `xenon_core::shape_kind`'s match arms at all, so
//! both fell through to the `PathKind::Rect` bounding-box fallback and
//! rendered as plain filled rectangles — the identical failure mode
//! rounds 4–6 already closed for `rightArrow`/`leftArrow`,
//! `curvedConnector2`–`5` and `snip1Rect`/`snip2SameRect`.
//!
//! Both presets differ from every earlier round in one structural way:
//! their real `<a:pathLst>` has **several sub-paths** with different
//! fill/stroke roles (the disk: filled silhouette + a stroke-only lip
//! arc; the smiley: filled face + `darkenLess` eyes + a stroke-only
//! mouth). This engine's path builders each emit one sub-path, so each
//! `match` arm issues several backend calls instead — which is exactly
//! what the sample points below check: a shape that painted only its
//! *outline* sub-path would pass a "corner is white" test but fail the
//! lip/mouth/eye ones.
//!
//! Every device-pixel sample point below is hand-derived from the
//! formulas `PathKind::disk_points`/`::disk_lip_points`/
//! `::smiley_eye_local_rects`/`::smiley_mouth_points` state in their own
//! doc comments, evaluated at this file's own `w=120, h=80` box.
//! Deliberately a **non-square** (3:2 landscape) box: it catches a
//! formula that applied a `w`-fraction to the `h` axis (or vice versa),
//! which a square box would hide — the same discipline round 6's own
//! doc comment states, even though (unlike the snip/arrow presets) both
//! of round 7's presets are verified free of any `ss = min(w, h)`
//! cross-dimension term.
//!
//! Deliberately a **brand-new file**, not an addition to
//! `preset_geometry_shapes_round6.rs` (this project's own established
//! precedent, that file's own doc comment says the same about round 5) —
//! its own package-building helpers are self-contained duplicates of that
//! pattern, not a shared import, for the same reason.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// A minimal, spec-legal ZIP writer (stored, no compression) — the same
/// byte-for-byte technique `render_e2e.rs`'s/round1-6's own `build_zip`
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

/// One 120x80px (1143000x762000 EMU) shape at `slot`'s left edge (each
/// slot is 140px wide, leaving a 20px white gutter after each 120px-wide
/// shape so pixel sampling for one shape can never bleed into its
/// neighbor), declaring `prst_geom` verbatim, a direct `accent1`
/// scheme-color fill (`FF0000` in this file's own theme) and a 4px-wide
/// pure-blue outline.
///
/// The **explicit contrasting outline color** is what makes this round's
/// stroke-only sub-paths testable at all: the disk's lip arc and the
/// smiley's mouth are `fill="none"` sub-paths that paint in the shape's
/// own line color, so a blue line over a red fill lets a single pixel
/// sample distinguish "the stroke-only sub-path was painted here" from
/// "this is just fill" (round 5's own `preset_geometry_shapes_round5.rs`
/// uses the same explicit-`<a:ln w="38100">` technique for
/// `curvedConnector*`, which is likewise never filled).
fn shape_xml(id: u32, slot: u32, prst_geom: &str) -> String {
    let x = slot * 140 * 9525;
    format!(
        r#"<p:sp>
      <p:nvSpPr><p:cNvPr id="{id}" name="Shape{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="{x}" y="0"/><a:ext cx="1143000" cy="762000"/></a:xfrm>
        {prst_geom}
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
        <a:ln w="38100"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>
      </p:spPr>
    </p:sp>"#
    )
}

/// A minimal, complete package (content types, package rels,
/// presentation, one slide, slideLayout, slideMaster, theme) with one
/// slide holding four 120x80px shapes, left to right: a `rect` control,
/// `flowChartMagneticDisk` (which has no `<a:avLst>` at all), `smileyFace`
/// at its own default `adj=4653` restated explicitly (exactly what the
/// confirmed-bug fixture authors), and `smileyFace` at `adj=-4653` — the
/// far end of the preset's own `pin -4653 adj 4653` range, which draws a
/// frown.
fn build_preset_geometry_round7_package() -> Vec<u8> {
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

    // 560 x 80 px slide -- four 140px-wide slots.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="5334000" cy="762000"/>
</p:presentation>"#;

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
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
            r#"<a:prstGeom prst="flowChartMagneticDisk"><a:avLst/></a:prstGeom>"#
        ),
        shape_xml(
            4,
            2,
            r#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val 4653"/></a:avLst></a:prstGeom>"#
        ),
        shape_xml(
            5,
            3,
            r#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val -4653"/></a:avLst></a:prstGeom>"#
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

/// True when a sampled pixel is dominated by this file's own pure-blue
/// *line* color rather than its pure-red *fill* — the discriminator for
/// "a stroke-only sub-path painted here". Robust under antialiasing: a
/// blue/red or blue/white blend still has more blue than red, while
/// plain fill (`255,0,0`), a darkened eye (`~207,0,0`) and background
/// white (`255,255,255`) all have blue <= red.
fn is_line_colored(px: [u8; 4]) -> bool {
    px[2] > px[0]
}

/// The full-stack proof: `render_slide_png_with_theme` (the exact public
/// entry point a real caller, the `xenon` CLI included, would use) on a
/// real, if hand-built, `.pptx` byte package renders
/// `flowChartMagneticDisk` as a true cylinder and `smileyFace` as a true
/// face — not the pre-fix `PathKind::Rect` fallback. Every "should be
/// white" sample point below sits *inside* that shape's own 120x80
/// bounding box, so a regression back to `Rect` flips it from white to
/// red; every "should be line-colored" point proves a stroke-only
/// sub-path that a bounding-box fallback has no way to draw at all.
#[test]
fn real_pptx_bytes_render_magnetic_disk_and_smiley_face_as_their_true_geometry() {
    let bytes = build_preset_geometry_round7_package();
    let package =
        Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()).expect("opens");
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "exactly one slide part");
    let png_bytes = render_slide_png_with_theme(&bytes, &names[0], SCALE_FX_ONE).expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (560, 80),
        "the declared 560x80px slide size"
    );

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Slot `n` occupies device x in [n*140, n*140+120), y in [0, 80).
    let local = |slot: u32, x: u32, y: u32| px(slot * 140 + x, y);

    // ---------------------------------------------------------------
    // Slot 0: `rect` control -- unchanged, re-proven here because this
    // is a standalone package with its own box size and line width.
    // ---------------------------------------------------------------
    assert_eq!(local(0, 6, 6), RED, "rect control: near top-left filled");
    assert_eq!(
        local(0, 113, 73),
        RED,
        "rect control: near bottom-right filled -- the very corner a \
         disk/smiley must leave empty"
    );
    assert_eq!(local(0, 60, 40), RED, "rect control: center filled");

    // ---------------------------------------------------------------
    // Slot 1: `flowChartMagneticDisk`, no `avLst`. At w=120,h=80 the
    // preset's own `w="6" h="6"` path box puts the disk-face ellipse at
    // center (60, 80/6 = 13.333) with radii (60, 13.333) and the base
    // ellipse at center (60, 80*5/6 = 66.667) with the same radii; the
    // silhouette is the top half of the first, the two vertical sides,
    // and the bottom half of the second.
    // ---------------------------------------------------------------
    // All four bounding-box corners fall outside the cylinder: at x=2,
    // ((2-60)/60)^2 = 0.934, and ((2-13.333)/13.333)^2 = 0.722, summing
    // to 1.657 > 1 -- outside the top ellipse, and above it (y=2 <
    // 13.333), so outside the silhouette entirely. A `Rect` fallback
    // fills every one of these.
    assert_eq!(
        local(1, 2, 2),
        WHITE,
        "disk: top-left bounding-box corner is empty -- the top arc \
         sweeps away from it; a plain Rect fallback would fill this"
    );
    assert_eq!(
        local(1, 117, 2),
        WHITE,
        "disk: top-right bounding-box corner is empty, same reason"
    );
    assert_eq!(
        local(1, 2, 77),
        WHITE,
        "disk: bottom-left bounding-box corner is empty -- the base arc \
         sweeps away from it (y=77 > 66.667, and the point is outside \
         that ellipse)"
    );
    assert_eq!(
        local(1, 117, 77),
        WHITE,
        "disk: bottom-right bounding-box corner is empty, same reason"
    );
    // The body itself is filled edge to edge between the two arcs.
    assert_eq!(local(1, 60, 40), RED, "disk: body center filled");
    assert_eq!(
        local(1, 4, 40),
        RED,
        "disk: left side filled at mid-height (just inside the 4px \
         outline that runs along x=0) -- the cylinder is full-width in \
         its middle band, only its corners are cut away"
    );
    assert_eq!(
        local(1, 60, 4),
        RED,
        "disk: top-arc apex region filled -- the arc reaches y=0 at \
         x=60, so this sits inside the fill and clear of the 4px \
         outline"
    );
    assert_eq!(
        local(1, 60, 76),
        RED,
        "disk: base-arc apex region filled -- mirror of the top"
    );
    // The stroke-only sub-path 2: the near lip of the top disk face, a
    // half-ellipse from (120, 13.333) through (60, 26.667) back to
    // (0, 13.333). At x=60 it sits at y=26.667, and the 4px stroke
    // covers y in [24.67, 28.67] -- pixel row 26 (center 26.5) is dead
    // center of it. This is the line that makes the shape read as a
    // drum; nothing a bounding-box fallback draws can produce it.
    assert!(
        is_line_colored(local(1, 60, 26)),
        "disk: the stroke-only lip arc of the top face is painted at \
         (60,26); got {:?}",
        local(1, 60, 26)
    );
    assert!(
        !is_line_colored(local(1, 60, 40)),
        "disk: the body well below the lip is plain fill, not line \
         color -- proves the lip is a bounded arc, not a flood; got {:?}",
        local(1, 60, 40)
    );

    // ---------------------------------------------------------------
    // Slot 2: `smileyFace`, adj=4653 (the preset's own default, and the
    // exact value the confirmed-bug fixture authors). At w=120,h=80 the
    // face is the inscribed ellipse (center (60,40), radii (60,40));
    // the eyes are ellipses of radii (120*1125/21600, 80*1125/21600) =
    // (6.25, 4.167) centered at ((7340/21600)*120, (7570/21600)*80) =
    // (40.78, 28.04) and ((14260/21600)*120, same y) = (79.22, 28.04);
    // the mouth's own quadratic Bezier runs (27.48, 57.44) -> control
    // (60, 72.33) -> (92.44, 57.44), so its lowest point is at
    // y = (57.44 + 2*72.33 + 57.44)/4 = 64.89 near x=60.
    // ---------------------------------------------------------------
    // ((2-60)/60)^2 + ((2-40)/40)^2 = 0.934 + 0.903 = 1.837 > 1: the
    // bounding-box corner is outside the face ellipse. This is exactly
    // what the old rect fallback got wrong.
    assert_eq!(
        local(2, 2, 2),
        WHITE,
        "smiley: top-left bounding-box corner is outside the face \
         ellipse and must be background; a plain Rect fallback would \
         fill this"
    );
    assert_eq!(
        local(2, 117, 77),
        WHITE,
        "smiley: bottom-right bounding-box corner is likewise outside \
         the face ellipse"
    );
    assert_eq!(
        local(2, 60, 40),
        RED,
        "smiley: the face's own center is plain fill -- below the eyes \
         (which end at y=32.2) and above the mouth stroke (which starts \
         at y=62.9)"
    );
    // The eyes: `fill="darkenLess"`, so each is a *darker* version of
    // the shape's own fill, not the fill itself and not the background.
    // Hand-computed for this file's own `FF0000` fill: shading in
    // linear-light by this engine's `SMILEY_EYE_DARKEN_LESS_SHADE`
    // (0.625) gives 255 -> 1.055*0.625^(1/2.4) - 0.055 = 0.8124 of full
    // scale = 207.2/255, i.e. red ~207 with green/blue still 0. The
    // range below absorbs the last-bit rounding of this engine's own
    // pinned linear-sRGB LUT; `xenon_raster::render`'s own
    // `smiley_eye_fill_matches_the_real_powerpoint_exports_own_measured_eye_color`
    // pins the exact value against a real PowerPoint export.
    for (slot, cx) in [(2u32, 41u32), (2, 79)] {
        let eye = local(slot, cx, 28);
        assert!(
            (200..=214).contains(&eye[0]) && eye[1] == 0 && eye[2] == 0 && eye[3] == 255,
            "smiley: the eye at ({cx},28) is a darkenLess shade of the \
             fill (expected red ~207, green/blue 0); got {eye:?}"
        );
    }
    assert_eq!(
        local(2, 60, 28),
        RED,
        "smiley: the gap between the two eyes (left eye ends at x=47.0, \
         right eye starts at x=73.0) is plain fill -- proves the eyes \
         are two bounded ellipses, not one wide band"
    );
    // The stroke-only mouth.
    assert!(
        is_line_colored(local(2, 60, 64)),
        "smiley: the stroke-only mouth is painted at its own lowest \
         point (60,64); got {:?}",
        local(2, 60, 64)
    );
    assert!(
        !is_line_colored(local(2, 60, 57)),
        "smiley: at adj=+4653 the mouth bows *downward*, so y=57 at \
         mid-width is still plain face fill; got {:?}",
        local(2, 60, 57)
    );

    // ---------------------------------------------------------------
    // Slot 3: `smileyFace`, adj=-4653 -- the far, negative end of the
    // preset's own `pin -4653 adj 4653` range. Now dy2 = -0.04653, so
    // y2 = y3 + 0.04653 = 64.89 and y5 = y3 - 3*0.04653 = 50.0: the
    // control point sits *above* the endpoints and the identical
    // formula draws a frown, mirrored about y = (64.89+50.0+64.89)/4 =
    // 57.44 at mid-width. The two assertions below are exactly slot 2's
    // pair with their rows swapped.
    // ---------------------------------------------------------------
    assert!(
        is_line_colored(local(3, 60, 57)),
        "frown: at adj=-4653 the mouth's *highest* point is at y=57.44 \
         near mid-width, so the stroke lands here -- the row that was \
         plain fill for the smile; got {:?}",
        local(3, 60, 57)
    );
    assert!(
        !is_line_colored(local(3, 60, 64)),
        "frown: y=64 at mid-width is plain fill -- the row that carried \
         the smile's stroke. Together with the assertion above this \
         proves a negative adj genuinely inverts the mouth rather than \
         being clamped away or ignored; got {:?}",
        local(3, 60, 64)
    );
    assert_eq!(
        local(3, 2, 2),
        WHITE,
        "frown: the face is still an ellipse -- adj touches only the \
         mouth"
    );
    let frown_eye = local(3, 41, 28);
    assert!(
        (200..=214).contains(&frown_eye[0]) && frown_eye[1] == 0 && frown_eye[2] == 0,
        "frown: the eyes are unaffected by adj; got {frown_eye:?}"
    );
}
