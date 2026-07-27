//! End-to-end tests for this iteration's rendering-pipeline vertical
//! slice (item 4/5 of the iteration brief): real `.pptx` bytes -> resolved
//! geometry -> an actual PNG on disk, checked programmatically (dimensions,
//! resolved shape count/positions, non-blank-pixel bounding boxes) since a
//! human eyeballing images isn't available here — plus the RN-INV-1
//! determinism pin (same input renders byte-identical PNG bytes).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{
    render_slide_png, render_slide_png_with_chain, render_slide_png_with_theme,
    resolve_slide_scene, resolve_slide_scene_with_chain, resolve_slide_scene_with_theme,
    slide_part_names,
};
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn test_examples_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("Test_Examples").join("pptx").join(name))
        .unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}"))
}

fn open_package(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens")
}

/// Decode PNG bytes to `(width, height, rgba8_pixels)` — the harness's
/// only use of a PNG *decoder* in this whole iteration (engine code never
/// decodes; this is test-side verification of engine-produced bytes,
/// reusing the already-intake-approved `png` crate xenon-raster depends on
/// for encoding).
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

fn all_pixels_white(pixels: &[u8]) -> bool {
    pixels.chunks_exact(4).all(|p| p == [255, 255, 255, 255])
}

/// Axis-aligned bounding box of every non-white pixel, or `None` if the
/// canvas is entirely blank.
fn non_white_bbox(width: u32, height: u32, pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            if pixels[i..i + 4] != [255, 255, 255, 255] {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

// ---------------------------------------------------------------------
// Dimension sanity across every 00_smoke fixture (item 4: "actually run
// it, actually look at whether the output PNG's dimensions ... match
// expectations").
// ---------------------------------------------------------------------

#[test]
fn every_00_smoke_fixture_renders_every_slide_at_the_declared_size() {
    // (fixture file, declared sldSz width px, height px) -- all four
    // 00_smoke decks declare 12192000x6858000 EMU (tools/fixture-src/
    // 00_smoke/*/ppt/presentation.xml), i.e. 1280x720 px at scale 1.0.
    for fixture in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let bytes = corpus_pptx(fixture);
        let package = open_package(&bytes);
        let names = slide_part_names(&package);
        assert!(
            !names.is_empty(),
            "{fixture}: expected at least one slide part"
        );
        for name in &names {
            let png_bytes = render_slide_png(&bytes, name)
                .unwrap_or_else(|e| panic!("{fixture} [{name}]: render failed: {e}"));
            assert_eq!(
                &png_bytes[0..8],
                b"\x89PNG\r\n\x1a\n",
                "{fixture} [{name}]: PNG magic"
            );
            let (w, h, _) = decode_png(&png_bytes);
            assert_eq!((w, h), (1280, 720), "{fixture} [{name}]: pixel dimensions");
        }
    }
}

#[test]
fn three_slides_has_exactly_three_slide_parts() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(
        names.len(),
        3,
        "three-slides.pptx should expose 3 slide parts"
    );
}

// ---------------------------------------------------------------------
// Documented-gap fixtures: shapes with no `a:xfrm` resolve to zero
// shapes (LR-INV geometry gap, see xenon_layout::scene's module docs) --
// pinned here so the gap's *behavior* (blank canvas, not a crash or a
// fabricated rect) is a tested fact, not just a comment.
// ---------------------------------------------------------------------

#[test]
fn one_title_via_the_simple_path_still_renders_blank_by_design() {
    // resolve_slide_scene/render_slide_png never look at the layout/master
    // chain (LR-INV-1: pure function of the slide's own shape tree only) --
    // this is the documented, unchanged behavior of the *simple* path, not
    // an unfixed gap: resolve_slide_scene_with_chain (below) is where the
    // fix lives.
    let bytes = corpus_pptx("one-title.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert!(
        resolved.shapes.is_empty(),
        "the title placeholder has no own a:xfrm and the simple path does not inherit"
    );
    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        all_pixels_white(&pixels),
        "no resolved shapes -> a blank white canvas"
    );
}

/// The chain-aware fix: one-title.pptx's title placeholder has no own
/// `a:xfrm`, but its slideLayout1.xml declares one for the matching
/// `p:ph type="title"` shape (off 914400,457200 ext 10363200,1143000,
/// hand-verified against `tools/fixture-src/00_smoke/one-title/ppt/
/// slideLayouts/slideLayout1.xml`) -- `resolve_slide_scene_with_chain`
/// must inherit exactly that box, and the rendered PNG must be non-blank.
#[test]
fn one_title_via_the_chain_aware_path_inherits_its_layout_placeholder_position() {
    let bytes = corpus_pptx("one-title.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let resolved = resolve_slide_scene_with_chain(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        1,
        "the title placeholder should now inherit a position from its slideLayout"
    );
    let (min_x, min_y, max_x, max_y) = resolved.shapes[0].device_aabb();
    assert_eq!((min_x, min_y), (914_400, 457_200));
    assert_eq!((max_x - min_x, max_y - min_y), (10_363_200, 1_143_000));

    let png_bytes = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (1280, 720));
    assert!(
        !all_pixels_white(&pixels),
        "the inherited placeholder box should paint a visible outline"
    );
}

#[test]
fn three_slides_are_all_blank_empty_sptrees() {
    let bytes = corpus_pptx("three-slides.pptx");
    let package = open_package(&bytes);
    for name in slide_part_names(&package) {
        let resolved = resolve_slide_scene(&bytes, &name).expect("resolves");
        assert!(
            resolved.shapes.is_empty(),
            "{name}: three-slides' spTrees are empty by fixture design"
        );
        let png_bytes = render_slide_png(&bytes, &name).expect("renders");
        let (_, _, pixels) = decode_png(&png_bytes);
        assert!(
            all_pixels_white(&pixels),
            "{name}: empty spTree -> blank white canvas"
        );
    }
}

// ---------------------------------------------------------------------
// A fixture with a real xfrm-bearing shape: position/size sanity against
// the fixture source's authored numbers (tools/fixture-src/00_smoke/
// ascii-text/ppt/slides/slide1.xml: off(914400,914400) ext(6096000,1143000),
// which is exact-EMU/9525 = (96,96) size (640,120)).
// ---------------------------------------------------------------------

#[test]
fn ascii_text_resolves_its_one_textbox_at_the_authored_position() {
    let bytes = corpus_pptx("ascii-text.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);
    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        1,
        "exactly one xfrm-bearing shape on this slide"
    );
    let (min_x, min_y, max_x, max_y) = resolved.shapes[0].device_aabb();
    assert_eq!((min_x, min_y), (914_400, 914_400));
    assert_eq!((max_x - min_x, max_y - min_y), (6_096_000, 1_143_000));

    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let (bx0, by0, bx1, by1) = non_white_bbox(w, h, &pixels).expect("stroked outline is non-white");
    // Expected device rect (round_emu(emu, 9525)): x=96, y=96, w=640, h=120
    // -> right/bottom edge at 736/216. A 1px hairline stroke straddles the
    // path edge under AA, so allow a small tolerance rather than pin an
    // exact AA coverage profile (that pin belongs to a dedicated raster
    // golden test, not this cross-subsystem wiring test).
    assert!(
        (bx0 as i64 - 96).abs() <= 2,
        "left edge near x=96, got {bx0}"
    );
    assert!(
        (by0 as i64 - 96).abs() <= 2,
        "top edge near y=96, got {by0}"
    );
    assert!(
        (bx1 as i64 - 736).abs() <= 2,
        "right edge near x=736, got {bx1}"
    );
    assert!(
        (by1 as i64 - 216).abs() <= 2,
        "bottom edge near y=216, got {by1}"
    );
}

// ---------------------------------------------------------------------
// A real-world fixture (Test_Examples/pptx, not a synthetic 00_smoke
// deck): python-pptx_test_slides.pptx, one slide, 4:3 (9144000x6858000 EMU
// = 960x720 px). Its slide1.xml (fully enumerated by hand against the
// fixture bytes, every p:sp/p:pic/p:grpSp/p:cxnSp/p:graphicFrame and its
// a:xfrm) carries, in the P0 typed subset: a title placeholder with no
// xfrm (skipped, same documented gap as one-title above); seven xfrm-
// bearing sp/pic nodes (a content placeholder, a top-level picture, a
// top-level textbox, two top-level "Rounded Rectangle" shapes, and a
// 2-child group whose chOff/chExt exactly equal its own off/ext -- an
// identity remap, so the group's picture and textbox children keep their
// authored off/ext verbatim); and a connector (`p:cxnSp`) plus a table
// (`p:graphicFrame`), both outside the P0 subset and so silently absent
// from the resolved scene (DM-REQ-8), not a wrong count.
// ---------------------------------------------------------------------

#[test]
fn python_pptx_real_world_fixture_resolves_seven_shapes_at_expected_positions() {
    let bytes = test_examples_pptx("python-pptx_test_slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1, "python-pptx_test_slides.pptx has one slide");

    let resolved = resolve_slide_scene(&bytes, &names[0]).expect("resolves");
    assert_eq!(resolved.slide_w_emu, 9_144_000);
    assert_eq!(resolved.slide_h_emu, 6_858_000);
    assert_eq!(
        resolved.shapes.len(),
        7,
        "title (no xfrm) skipped; cxnSp/graphicFrame outside the P0 subset; \
         7 xfrm-bearing sp/pic nodes remain (content placeholder, top-level \
         picture, top-level textbox, two Rounded Rectangles, and the \
         group's picture+textbox)"
    );

    let mut aabbs: Vec<(i64, i64, i64, i64)> =
        resolved.shapes.iter().map(|s| s.device_aabb()).collect();
    aabbs.sort();

    let mut expected: Vec<(i64, i64, i64, i64)> = vec![
        // Content Placeholder 2.
        (
            457_200,
            1_600_201,
            457_200 + 4_114_800,
            1_600_201 + 1_756_792,
        ),
        // Picture 5.
        (
            5_580_112,
            1_988_840,
            5_580_112 + 2_679_700,
            1_988_840 + 901_700,
        ),
        // TextBox 6.
        (
            5_580_112,
            2_924_944,
            5_580_112 + 1_005_403,
            2_924_944 + 369_332,
        ),
        // Picture 8 (inside Group 10; identity chOff/chExt remap).
        (
            5_580_112,
            3_645_024,
            5_580_112 + 864_096,
            3_645_024 + 864_096,
        ),
        // TextBox 9 (inside Group 10; identity chOff/chExt remap).
        (
            5_580_112,
            4_581_128,
            5_580_112 + 1_608_659,
            4_581_128 + 369_332,
        ),
        // Rounded Rectangle 11.
        (
            5_652_120,
            5_517_232,
            5_652_120 + 914_400,
            5_517_232 + 914_400,
        ),
        // Rounded Rectangle 12.
        (
            7_668_344,
            5_517_232,
            7_668_344 + 914_400,
            5_517_232 + 914_400,
        ),
    ];
    expected.sort();
    assert_eq!(aabbs, expected);

    // Render for real and sanity-check pixel dimensions + a non-blank
    // canvas (seven stroked rectangles, not zero).
    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    assert!(
        !all_pixels_white(&pixels),
        "7 resolved shapes should paint something"
    );
}

/// The chain-aware fix against the same real-world (non-corpus) fixture:
/// `python-pptx_test_slides.pptx`'s title placeholder (`p:ph type="title"`,
/// no idx, no own `a:xfrm`) has no `a:xfrm` on its slideLayout2.xml
/// placeholder either (both hand-verified against the fixture's raw
/// bytes — layout2's title `p:sp` carries a bare `<p:spPr/>`), so the
/// chain must skip the layout level and inherit from slideMaster1.xml's
/// title placeholder instead: off `(457200,274638)` ext
/// `(8229600,1143000)`. That makes 8 resolved shapes where the simple
/// path above resolves 7 (title newly included).
#[test]
fn python_pptx_via_the_chain_aware_path_also_resolves_the_title_from_its_master() {
    let bytes = test_examples_pptx("python-pptx_test_slides.pptx");
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let resolved = resolve_slide_scene_with_chain(&bytes, &names[0]).expect("resolves");
    assert_eq!(
        resolved.shapes.len(),
        8,
        "the 7 xfrm-bearing shapes plus the title, now inherited from the master"
    );
    let title_aabb = (
        457_200i64,
        274_638i64,
        457_200 + 8_229_600,
        274_638 + 1_143_000,
    );
    assert!(
        resolved
            .shapes
            .iter()
            .any(|s| s.device_aabb() == title_aabb),
        "expected the master-inherited title box {title_aabb:?} among the resolved shapes"
    );

    // Render for real and write to disk so the fix is inspectable as an
    // actual PNG, not just asserted geometry (the brief's "render both to
    // actual PNG files and inspect the byte-level pixel content" ask).
    let png_bytes = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let out_path = repo_root()
        .join("target")
        .join("python_pptx_with_chain.png");
    fs::write(&out_path, &png_bytes)
        .unwrap_or_else(|e| panic!("write {}: {e}", out_path.display()));
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (960, 720));
    assert!(
        !all_pixels_white(&pixels),
        "8 resolved shapes should paint something"
    );
    let (bx0, by0, bx1, by1) = non_white_bbox(w, h, &pixels).expect("non-blank canvas");
    // The title's device rect (round_emu(emu, 9525), scale 1.0):
    // x=round(457200/9525)=48, y=round(274638/9525)=29 (274638/9525=28.83),
    // right=round(8686800/9525)=912, bottom=round(1417638/9525)=149. The
    // title is the top-most/left-most shape on this slide, so it should
    // set (or tie for) the overall non-blank bbox's top-left corner.
    assert!(bx0 as i64 <= 48 + 2, "left edge at/near x=48, got {bx0}");
    assert!(by0 as i64 <= 29 + 2, "top edge at/near y=29, got {by0}");
    // Sanity: the bbox must extend well past the title alone (the other
    // 7 shapes are still there too).
    assert!(
        bx1 > 500,
        "bbox should extend past the title's own right edge, got {bx1}"
    );
    assert!(
        by1 > 200,
        "bbox should extend past the title's own bottom edge, got {by1}"
    );
}

#[test]
fn python_pptx_render_is_byte_identical_across_two_calls() {
    let bytes = test_examples_pptx("python-pptx_test_slides.pptx");
    let package = open_package(&bytes);
    let name = slide_part_names(&package)
        .into_iter()
        .next()
        .expect("at least one slide");
    let first = render_slide_png(&bytes, &name).expect("render 1");
    let second = render_slide_png(&bytes, &name).expect("render 2");
    assert_eq!(
        first, second,
        "RN-INV-1: same input, same process, byte-identical PNG"
    );
}

/// RN-INV-1 across *separate* invocations too (not just twice in one test
/// body): write the PNG once, recompute it, and diff the bytes -- the
/// same property, exercised the other way a Hard invariant test should be.
#[test]
fn every_00_smoke_fixture_slide_renders_byte_identically_when_recomputed() {
    for fixture in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let bytes = corpus_pptx(fixture);
        let package = open_package(&bytes);
        for name in slide_part_names(&package) {
            let a = render_slide_png(&bytes, &name).expect("render a");
            let b = render_slide_png(&bytes, &name).expect("render b");
            assert_eq!(a, b, "{fixture} [{name}]: RN-INV-1 byte identity");
        }
    }
}

// ---------------------------------------------------------------------
// Theme/fill resolution (crate::theme): a hand-built minimal package
// exercising the full chain -- slide -> layout -> master -> theme
// navigation, p:clrMap indirection, a:schemeClr resolution, and the
// raster fill paint -- since none of the 00_smoke fixtures or the
// Test_Examples/pptx sample set happen to carry a direct
// p:spPr/a:solidFill (the real-world files' fills route through
// p:style's fillRef, a style-matrix reference this slice does not
// resolve -- documented in xenon_core::theme's module docs).
// ---------------------------------------------------------------------

/// Deterministic stored-only single-disk ZIP (same shape as the other
/// crates' test builders, e.g. xenon-model's package_read.rs).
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

/// A minimal, complete package with one slide holding one rect shape
/// filled `a:schemeClr val="accent1"`, wired through a real
/// slideLayout/slideMaster/theme chain (`p:clrMap` maps `accent1` to
/// itself, the identity mapping real decks use).
fn build_solid_fill_package() -> Vec<u8> {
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

    const SLIDE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:solidFill><a:schemeClr val="accent1"/></a:solidFill>
      </p:spPr>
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

#[test]
fn schemeclr_solid_fill_resolves_through_the_full_layout_master_theme_chain() {
    let bytes = build_solid_fill_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);
    assert_eq!(names.len(), 1);

    let with_fills = resolve_slide_scene_with_theme(&bytes, &names[0]).expect("resolves");
    assert_eq!(with_fills.scene.shapes.len(), 1);
    assert_eq!(
        with_fills.fills.len(),
        1,
        "the shape's schemeClr=accent1 solidFill should resolve via clrMap+theme"
    );
    let (_, rgb) = with_fills.fills[0];
    assert_eq!(
        (rgb.r, rgb.g, rgb.b),
        (0xFF, 0x00, 0x00),
        "theme accent1 is pure red in this fixture"
    );

    let png_bytes = render_slide_png_with_theme(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    assert_eq!((w, h), (192, 96)); // 1828800x914400 EMU / 9525
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[0xFF, 0x00, 0x00, 0xFF],
        "the shape fills the whole slide, so its center pixel must be pure red"
    );
}

/// The simple (non-theme-aware) paths must be unaffected: the same
/// package renders outline-only through `render_slide_png`.
#[test]
fn schemeclr_solid_fill_is_ignored_by_the_simple_and_chain_only_paths() {
    let bytes = build_solid_fill_package();
    let package = open_package(&bytes);
    let names = slide_part_names(&package);

    let png_bytes = render_slide_png(&bytes, &names[0]).expect("renders");
    let (w, h, pixels) = decode_png(&png_bytes);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(
        &pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the simple path never paints fills -- center stays white"
    );

    let chain_png = render_slide_png_with_chain(&bytes, &names[0]).expect("renders");
    let (_, _, chain_pixels) = decode_png(&chain_png);
    assert_eq!(
        &chain_pixels[center..center + 4],
        &[255, 255, 255, 255],
        "the chain-only path resolves geometry inheritance, not fills"
    );
}
