//! Real-file regression coverage for the slide background *picture* fill
//! (`p:bg/p:bgPr/a:blipFill`, `xenon_core::image::
//! resolve_slide_background_image`) -- a separate, additive feature from
//! this crate's existing background *solid-color* chain
//! (`xenon_core::theme::resolve_slide_background`), which never resolves
//! anything for a `blipFill` background (see that function's own doc
//! comment: `bg_solid_fill` only reads `a:solidFill`).
//!
//! `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's own `p:bg` is exactly
//! this: `<p:bg><p:bgPr><a:blipFill rotWithShape="1"><a:blip
//! r:embed="rId2"/><a:tile tx="0" ty="0" sx="100000" sy="100000"
//! flip="none" algn="tl"/></a:blipFill><a:effectLst/></p:bgPr></p:bg>` --
//! a light-blue paper-texture image (`ppt/media/image1.png`, 128x128px)
//! authored as a `a:tile` fill. Before this session's fix, the slide's
//! whole background rendered as plain opaque white (the pre-existing
//! solid-color chain's own documented default when nothing in *its own*
//! chain resolves) -- the single largest whole-slide pixel-diff gap
//! against a real PowerPoint export of this same slide. This module's
//! own new resolver is a deliberately narrow first slice: it always
//! *stretches* the decoded image to the slide's own full pixel
//! dimensions, regardless of whether the authored fill is `a:stretch` or
//! (as here) `a:tile` -- see `resolve_slide_background_image`'s own doc
//! comment for the full scope account. This is real, visible progress
//! (no longer blank white) even though it does not yet reproduce the
//! real file's own *repeating* texture pattern.
//!
//! A separate `zz_bg_image_verify.rs` throwaway example (deleted at the
//! end of this session, this crate's own established `zz_*.rs` scratch-
//! example convention) was used to visually confirm the rendered PNG
//! during development -- not part of this file's own automated
//! assertions, which check only byte-level/pixel-level facts a reviewer
//! can re-verify without eyeballing an image.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::image::resolve_slide_background_image;
use xenon_core::render::{render_slide_png_with_theme, resolve_slide_scene_with_theme};
use xenon_core::theme::{
    bg_style_ref, bg_style_slot_blip_duotone, read_clr_map, read_color_scheme, ClrMap, ColorScheme,
};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// `Test_Examples/pptx/{name}` -- this repo's own untracked, ad hoc,
/// not-rights-cleared local corpus (`Test_Examples/README.md`). Copied
/// (not imported -- integration test files are separate crates, no
/// shared `tests/common` module exists to import from) from
/// `render_e2e.rs`'s own identically named/behaved helper: `None`, with
/// a `SKIPPED` message, rather than a panic, on a machine that does not
/// have this folder populated, so this test suite still passes cleanly
/// in an environment without the corpus.
fn test_examples_pptx_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join("pptx")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/pptx/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md; this \
             test only runs on a machine that has that folder populated)"
        );
        return None;
    }
    Some(fs::read(&path).unwrap_or_else(|e| panic!("read Test_Examples fixture {name}: {e}")))
}

/// Decode one of **this engine's own rendered PNGs**. The RGBA8 assertion
/// is a real invariant of the raster backend's own encoder output (every
/// `render_*_png_*` in `xenon_raster::render` writes 8-bit RGBA), which is
/// what lets every caller below index `pixels` as flat 4-byte groups.
///
/// Deliberately **not** usable for a source media part read back out of a
/// `.pptx`: an authored image carries whatever colour type its author
/// saved (`poi_pptx2svg.pptx`'s own `ppt/media/image1.png` is 8-bit
/// truecolor RGB, no alpha channel at all), so pointing this helper at one
/// asserts an invariant that only ever held for our own output. Use
/// [`png_header`] for that.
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

/// The `IHDR` facts of an **authored, third-party** PNG — width, height,
/// colour type and bit depth exactly as its own author wrote them, with no
/// assertion of its own about what those should be. The sibling of
/// [`decode_png`] for the one case that reads a media part straight out of
/// a `.pptx` rather than a PNG this engine itself just encoded.
fn png_header(bytes: &[u8]) -> (u32, u32, png::ColorType, png::BitDepth) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = decoder.read_info().expect("valid PNG");
    let info = reader.info();
    (info.width, info.height, info.color_type, info.bit_depth)
}

/// The resolver-level check: `resolve_slide_background_image`, called
/// with the real slide/layout/master raw trees and part names exactly
/// the way `xenon_core::render::resolve_slide_scene_with_theme` calls it
/// internally, must find the slide's own direct `p:bg/p:bgPr/a:blipFill/
/// a:blip@r:embed` (`rId2`) and resolve it, through the slide's own rels
/// part, to `ppt/media/image1.png`'s real raw bytes -- byte-for-byte,
/// never re-encoded, same "resolve verbatim, decode only at the raster
/// layer" posture `resolve_slide_images`' own existing tests already
/// establish for `p:pic` shapes.
#[test]
fn real_world_poi_pptx2svg_slide1_background_blip_fill_resolves_the_real_media_part_bytes() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(&pptx_bytes, &opc_limits, &xml_limits).expect("package opens");
    let part_name = "/ppt/slides/slide1.xml";
    let part = package.part(part_name).expect("slide1 part exists");
    let slide_tree = part.xml(&xml_limits).expect("valid slide xml");

    let mut diags = Vec::new();
    lift_part(slide_tree, part_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part");

    let (resolved, _tile, _fill_rect, _duotone, _alpha) = resolve_slide_background_image(
        slide_tree,
        part_name,
        None,
        None,
        None,
        None,
        None,
        None,
        &package,
        // This fixture resolves on the *direct* `p:bgPr/a:blipFill` path,
        // which reads no colors at all -- the clr_map/scheme pair only
        // gates the style-matrix-indirected `a:duotone` resolution, so
        // the empty defaults are the honest inputs here.
        &ClrMap::default(),
        &ColorScheme::default(),
    )
    .expect(
        "the slide's own direct p:bg/p:bgPr/a:blipFill must resolve without needing \
         any layout/master fallback at all",
    );

    let expected = package
        .part("/ppt/media/image1.png")
        .expect("media part exists")
        .bytes()
        .to_vec();
    assert_eq!(
        resolved, expected,
        "resolved background-image bytes must be the real media part's own raw \
         content, byte-for-byte, not re-encoded or otherwise altered"
    );

    // Sanity: this is a real, decodable PNG (128x128px per this fixture's
    // own authored texture tile), not just "some bytes were found" --
    // confirms the fixture's own real content still matches what this
    // test's own doc comment describes, so a future corpus change would
    // fail loudly here rather than silently validating nothing.
    //
    // Read through `png_header`, never `decode_png`: this is the *authored*
    // media part, whose own `IHDR` is what PowerPoint itself stored, not a
    // PNG this engine encoded. `ppt/media/image1.png` is 8-bit **truecolor
    // RGB** (colour type 2, no alpha channel) -- hand-verified straight out
    // of the fixture's own zip entry -- so `decode_png`'s RGBA8 assertion
    // (a real invariant of *our* encoder's output, and only of that) fails
    // on it for a reason having nothing to do with what this test targets.
    let (w, h, color_type, bit_depth) = png_header(&resolved);
    assert_eq!((w, h), (128, 128));
    assert_eq!(
        (color_type, bit_depth),
        (png::ColorType::Rgb, png::BitDepth::Eight),
        "the resolved bytes must still be this fixture's own authored, \
         un-re-encoded media part -- 8-bit truecolor RGB exactly as \
         PowerPoint stored it, never this engine's own RGBA output format"
    );
}

/// The same resolver, reached through the real, full
/// `resolve_slide_scene_with_theme` entry point (not called directly) --
/// confirms `SlideSceneWithFills::background_image` actually gets wired
/// up end to end, not just that the standalone function works in
/// isolation.
#[test]
fn real_world_poi_pptx2svg_slide1_scene_with_theme_carries_the_background_image() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let scene =
        resolve_slide_scene_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml").expect("resolves");
    assert!(
        scene.background_image.is_some(),
        "SlideSceneWithFills::background_image must be populated for this real file's \
         own directly-authored p:bg/p:bgPr/a:blipFill"
    );
}

/// The full end-to-end raster check: rendering this real slide through
/// [`render_slide_png_with_theme`] (the same entry point
/// `crates/xenon-core/examples/render_slide.rs` and this crate's own CLI
/// path use) must no longer leave the canvas's own base layer plain
/// opaque white -- the real, visible bug this session's fix closes.
/// Sampled at the slide's own top-left corner (device px (2, 2), just
/// inside the canvas edge): no real shape on this slide's own `p:spTree`
/// reaches that corner (the title/body placeholders all start well
/// inset from the slide edge on this fixture), so a non-white pixel
/// there can only come from the newly-painted background image, not
/// from an unrelated shape's own fill.
#[test]
fn real_world_poi_pptx2svg_slide1_renders_a_non_white_background_corner_pixel() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_pptx2svg.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (960, 720),
        "4:3 slide at scale 1.0 per its own sldSz"
    );

    let (x, y) = (2u32, 2u32);
    let i = ((y * width + x) * 4) as usize;
    let corner = &pixels[i..i + 4];
    assert_ne!(
        corner,
        [255, 255, 255, 255],
        "the slide's own top-left corner must no longer be plain opaque white now \
         that the p:bg/p:bgPr/a:blipFill background image paints as the canvas's \
         own base layer -- got {corner:?}"
    );
}

/// `p:bgRef` style-matrix indirection to a theme `a:bgFillStyleLst`
/// `blipFill` entry -- a *different* gap from the rest of this file's own
/// tests (which all cover the *direct* `p:bg/p:bgPr/a:blipFill` choice):
/// `EG_BackgroundProperties` is a choice, `p:bgPr` (direct) or `p:bgRef`
/// (style-matrix index), never both, and [`resolve_slide_background_image`]
/// previously only ever read the `p:bgPr` side of that choice.
///
/// `Test_Examples/pptx/lo_sd_tdf123684.pptx` (root-caused by rendering
/// slide1 through both this engine's own CLI and a real PowerPoint 16.0
/// COM-automation export of the same fixture and diffing the pixels --
/// PowerPoint shows a dark navy full-slide background with a large
/// diagonal-edged lighter highlight baked into a background image; this
/// engine, pre-fix, rendered plain opaque white -- 99% of the slide's own
/// pixels differed): slide1/slideLayout1 author no `p:bg` of their own at
/// all (confirmed by direct inspection of both parts' raw XML); the
/// slideMaster1 level is `<p:bg><p:bgRef idx="1003"><a:schemeClr
/// val="bg2"/></p:bgRef></p:bg>`. SPEC-04's own "1000-offset
/// `bgFillStyleLst`" convention means `idx="1003"` addresses that same
/// theme's `a:fmtScheme/a:bgFillStyleLst`'s **third** entry (`1003 -
/// 1000`), confirmed (via direct inspection of `ppt/theme/theme1.xml`) to
/// be `<a:blipFill rotWithShape="1"><a:blip r:embed="rId1">
/// <a:duotone>...</a:duotone></a:blip><a:stretch/></a:blipFill>` -- whose
/// `r:embed="rId1"` resolves, *not* through the master's own rels but
/// through the **theme part's own** `ppt/theme/_rels/theme1.xml.rels`
/// (confirmed present there, pointing at `../media/image1.jpeg`), to a
/// real embedded JPEG.
///
/// This resolver-level test is the direct [`resolve_slide_background_image`]
/// call, mirroring `real_world_poi_pptx2svg_slide1_background_blip_fill_
/// resolves_the_real_media_part_bytes`'s own shape but exercising the
/// `p:bgRef`-indirected branch instead of the direct one -- proving the
/// rId resolves against the *theme* part's rels specifically (passing the
/// wrong owning part here would resolve nothing at all, since
/// `theme1.xml.rels`'s own `rId1` has no counterpart in
/// `slideMaster1.xml.rels`).
///
/// **`a:duotone` is a disclosed, separate, deliberately out-of-scope
/// gap**: this resolver returns the raw, un-recolored image bytes: real
/// PowerPoint additionally applies the `a:duotone` two-color recolor
/// effect on top, which this engine does not implement yet (see
/// `xenon_core::theme::bg_style_slot_blip_embed`'s own doc comment). The
/// raw image is still a large, real fidelity improvement over the prior
/// fully-blank white background -- exactly the improvement this test
/// pins.
#[test]
fn real_world_lo_sd_tdf123684_slide1_background_bg_ref_resolves_the_theme_bg_fill_style_lst_blip() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(&pptx_bytes, &opc_limits, &xml_limits).expect("package opens");

    let slide_name = "/ppt/slides/slide1.xml";
    let slide_part = package.part(slide_name).expect("slide1 part exists");
    let slide_tree = slide_part.xml(&xml_limits).expect("valid slide xml");
    let mut diags = Vec::new();
    lift_part(slide_tree, slide_name, &mut diags)
        .expect("lifts without an internal-invariant error")
        .expect("shape-bearing part");

    let layout_name = "/ppt/slideLayouts/slideLayout1.xml";
    let layout_tree = package
        .part(layout_name)
        .expect("slideLayout1 part exists")
        .xml(&xml_limits)
        .expect("valid layout xml");

    let master_name = "/ppt/slideMasters/slideMaster1.xml";
    let master_tree = package
        .part(master_name)
        .expect("slideMaster1 part exists")
        .xml(&xml_limits)
        .expect("valid master xml");

    let theme_name = "/ppt/theme/theme1.xml";
    let theme_tree = package
        .part(theme_name)
        .expect("theme1 part exists")
        .xml(&xml_limits)
        .expect("valid theme xml");

    let clr_map = read_clr_map(master_tree).expect("slideMaster1 authors a p:clrMap");
    let scheme = read_color_scheme(theme_tree).expect("theme1 authors an a:clrScheme");

    let (resolved, _tile, _fill_rect, _duotone, _alpha) = resolve_slide_background_image(
        slide_tree,
        slide_name,
        Some(layout_tree),
        Some(layout_name),
        Some(master_tree),
        Some(master_name),
        Some(theme_tree),
        Some(theme_name),
        &package,
        &clr_map,
        &scheme,
    )
    .expect(
        "slideMaster1's own p:bgRef idx=1003 must resolve through theme1's own \
         a:bgFillStyleLst[3] (a:blipFill) to real image bytes -- neither slide1 nor \
         slideLayout1 author any p:bg of their own at all, so the master level is \
         the only one that can resolve anything in this real file",
    );

    let expected = package
        .part("/ppt/media/image1.jpeg")
        .expect("media part exists")
        .bytes()
        .to_vec();
    assert_eq!(
        resolved, expected,
        "resolved background-image bytes must be the real media part's own raw \
         content, byte-for-byte -- looked up through the *theme* part's own \
         relationships file (ppt/theme/_rels/theme1.xml.rels), never the \
         slideMaster's"
    );
}

/// [`real_world_lo_sd_tdf123684_slide1_background_bg_ref_resolves_the_theme_bg_fill_style_lst_blip`]'s
/// own [`resolve_slide_scene_with_theme`]-level counterpart -- confirms
/// the new `theme_tree`/`theme_part_name` plumbing this session threads
/// through that function's own call site actually reaches
/// [`SlideSceneWithFills::background_image`] end to end, not just that
/// the standalone resolver works in isolation.
#[test]
fn real_world_lo_sd_tdf123684_slide1_scene_with_theme_carries_the_bg_ref_background_image() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let scene =
        resolve_slide_scene_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml").expect("resolves");
    assert!(
        scene.background_image.is_some(),
        "SlideSceneWithFills::background_image must be populated for this real \
         file's own slideMaster1 p:bgRef idx=1003 -> theme1 a:bgFillStyleLst[3] \
         a:blipFill indirection"
    );
}

/// The full end-to-end raster check, this fixture's own counterpart to
/// `real_world_poi_pptx2svg_slide1_renders_a_non_white_background_corner_pixel`:
/// rendering slide1 through [`render_slide_png_with_theme`] must no
/// longer leave the canvas's own base layer plain opaque white. Sampled
/// at device px (2, 2), just inside the top-left corner: this fixture's
/// own slide1 shapes (confirmed by direct inspection of `ppt/slides/
/// slide1.xml`) all sit well inset from the slide edge, so a non-white
/// pixel at this corner can only come from the newly-painted background
/// image, not an unrelated shape's own fill.
#[test]
fn real_world_lo_sd_tdf123684_slide1_renders_a_non_white_background_corner_pixel() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!(
        (width, height),
        (1280, 720),
        "16:9 slide at scale 1.0 per its own sldSz (12192000 x 6858000 EMU)"
    );

    let (x, y) = (2u32, 2u32);
    let i = ((y * width + x) * 4) as usize;
    let corner = &pixels[i..i + 4];
    assert_ne!(
        corner,
        [255, 255, 255, 255],
        "the slide's own top-left corner must no longer be plain opaque white now \
         that slideMaster1's p:bgRef-indirected background image paints as the \
         canvas's own base layer -- got {corner:?}"
    );
}

// ---------------------------------------------------------------------
// `a:blip/a:duotone` (ECMA-376 §20.1.8.23) -- the two-color recolor
// applied to a background picture fill's own decoded pixels.
//
// Root-caused on `Test_Examples/pptx/lo_sd_tdf123684.pptx` slide1 by
// diffing this engine's own CLI render against a real PowerPoint 16.0
// COM-automation export: 99.01% of pixels differed, the single largest
// remaining whole-slide gap in this corpus. A prior run fixed the
// *resolution* half (the `p:bgRef idx="1003"` -> theme
// `a:bgFillStyleLst[3]` `a:blipFill` -> `ppt/media/image1.jpeg` chain, so
// the image loads and paints at all). What remained -- and what these
// tests pin -- is that same `a:blip`'s own `<a:duotone>` recolor child.
//
// The source image is a 696-byte LibreOffice default: a black field
// carrying a white, folded-corner page shape. Un-recolored, this engine
// painted it verbatim (near-black with a white diagonal-edged region).
// Real PowerPoint maps its luminance onto the duotone's own two
// `phClr`-substituted endpoint colors, producing a dark navy field with a
// lighter diagonal-edged highlight -- which is exactly what the two
// endpoints resolve to, and why essentially every pixel differed.
// ---------------------------------------------------------------------

/// The resolver-level check on the real fixture's real XML: theme1's own
/// `a:bgFillStyleLst`'s third entry (`p:bgRef idx="1003"` -> `1003 -
/// 1000`) is an `a:blipFill` whose `a:blip` authors (verbatim, confirmed
/// by direct inspection of `ppt/theme/theme1.xml`, not assumed):
///
/// ```xml
/// <a:duotone>
///   <a:schemeClr val="phClr"><a:shade val="69000"/><a:hueMod val="108000"/>
///     <a:satMod val="164000"/><a:lumMod val="74000"/></a:schemeClr>
///   <a:schemeClr val="phClr"><a:tint val="96000"/><a:hueMod val="88000"/>
///     <a:satMod val="140000"/><a:lumMod val="132000"/></a:schemeClr>
/// </a:duotone>
/// ```
///
/// Both children are `phClr`, so both substitute the `p:bgRef`'s own
/// `<a:schemeClr val="bg2"/>` -> slideMaster1's `p:clrMap` `bg2="dk2"` ->
/// theme1's `a:dk2` `<a:srgbClr val="1E5155"/>`, each then running its own
/// authored four-op transform chain.
///
/// Asserts the two exact resolved sRGB endpoints. Their *relationship* is
/// independently checkable from the authored XML above without trusting
/// this engine's arithmetic, and is asserted separately below: the first
/// endpoint carries `shade`+`lumMod<100%` (both darkening) so it must be
/// substantially darker than the second, which carries `tint`+`lumMod>100%`
/// (both lightening); and both must stay in the blue-dominant teal family
/// of the `#1E5155` base they substitute.
#[test]
fn real_world_lo_sd_tdf123684_theme_blip_duotone_resolves_both_phclr_endpoints() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(&pptx_bytes, &opc_limits, &xml_limits).expect("package opens");

    let master_tree = package
        .part("/ppt/slideMasters/slideMaster1.xml")
        .expect("slideMaster1 part exists")
        .xml(&xml_limits)
        .expect("valid master xml");
    let theme_tree = package
        .part("/ppt/theme/theme1.xml")
        .expect("theme1 part exists")
        .xml(&xml_limits)
        .expect("valid theme xml");

    let clr_map = read_clr_map(master_tree).expect("slideMaster1 authors a p:clrMap");
    let scheme = read_color_scheme(theme_tree).expect("theme1 authors an a:clrScheme");

    let style_ref = bg_style_ref(master_tree).expect("slideMaster1 authors p:bg/p:bgRef");
    assert_eq!(
        style_ref.idx, 1003,
        "this fixture's own master authors p:bgRef idx=\"1003\" -- the 1000-offset \
         convention routing into a:bgFillStyleLst's third entry"
    );

    let duotone = bg_style_slot_blip_duotone(
        theme_tree,
        style_ref.idx,
        &style_ref.fill,
        &clr_map,
        &scheme,
    )
    .expect(
        "theme1's own a:bgFillStyleLst[3] a:blipFill/a:blip authors an <a:duotone> \
         with two phClr children -- both must resolve through p:bgRef's own \
         a:schemeClr val=\"bg2\" -> p:clrMap bg2=\"dk2\" -> a:dk2 #1E5155",
    );

    // The independently-checkable relationship between the two endpoints,
    // derived from the authored ops alone (see this test's doc comment).
    let luma = |c: xenon_layout::color::ResolvedColor| -> u32 {
        (299 * u32::from(c.r) + 587 * u32::from(c.g) + 114 * u32::from(c.b) + 500) / 1000
    };
    assert!(
        luma(duotone.color1) + 40 < luma(duotone.color2),
        "the first endpoint (a:shade 69% + a:lumMod 74%, both darkening) must be \
         substantially darker than the second (a:tint 96% + a:lumMod 132%, both \
         lightening) -- got color1={:?} (luma {}) color2={:?} (luma {})",
        duotone.color1,
        luma(duotone.color1),
        duotone.color2,
        luma(duotone.color2),
    );
    for (label, c) in [("color1", duotone.color1), ("color2", duotone.color2)] {
        assert!(
            c.b > c.r,
            "{label} must stay in the blue-dominant teal family of the #1E5155 \
             (R=30 G=81 B=85) base both phClr children substitute -- got {c:?}"
        );
        assert_eq!(
            c.a, 255,
            "{label}: neither authored child carries an a:alpha/a:alphaMod/a:alphaOff \
             op, so both endpoints must resolve fully opaque -- got {c:?}"
        );
    }

    // The exact pinned endpoints. Recompute with UPDATE-then-eyeball
    // discipline only if the color-transform arithmetic itself changes.
    assert_eq!(
        (duotone.color1.r, duotone.color1.g, duotone.color1.b),
        DUOTONE_COLOR1_RGB,
        "first endpoint (luminance 0 / black source pixels)"
    );
    assert_eq!(
        (duotone.color2.r, duotone.color2.g, duotone.color2.b),
        DUOTONE_COLOR2_RGB,
        "second endpoint (luminance 255 / white source pixels)"
    );
}

/// The two exact resolved `a:duotone` endpoints for
/// `lo_sd_tdf123684.pptx`, shared between the resolver-level test above
/// (which pins them) and the raster-level test below (which proves the
/// painted pixels actually take these values) -- so the two halves of the
/// feature are checked against one agreed pair of numbers rather than
/// each against itself.
///
/// Independently cross-checked against a floating-point model of the
/// authored op chains (ordinary sRGB linearization + HSL, outside this
/// workspace), which predicts `(6, 45, 64)` and `(76, 141, 123)` -- so
/// these pinned values are corroborated by a second, unrelated
/// computation, not merely whatever this engine happened to emit. Small
/// deviations from that prediction are expected and legitimate: LR-A2 is
/// evaluated in Q16.16 fixed point against a 256-entry offline
/// linearization LUT (`xenon_layout::color`'s own module docs), not in
/// floating point.
const DUOTONE_COLOR1_RGB: (u8, u8, u8) = (6, 45, 64);
const DUOTONE_COLOR2_RGB: (u8, u8, u8) = (76, 141, 123);

/// The scene-level plumbing check: the resolved duotone must actually
/// reach [`xenon_core::render::SlideSceneWithFills::background_duotone`],
/// not just work in the standalone resolver -- the same "prove the
/// end-to-end thread, not only the leaf" posture
/// [`real_world_lo_sd_tdf123684_slide1_scene_with_theme_carries_the_bg_ref_background_image`]
/// already has for the image bytes themselves.
#[test]
fn real_world_lo_sd_tdf123684_scene_carries_the_resolved_background_duotone() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let scene =
        resolve_slide_scene_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml").expect("resolves");
    let duotone = scene.background_duotone.expect(
        "SlideSceneWithFills::background_duotone must carry this fixture's own resolved a:duotone",
    );
    assert_eq!(
        (duotone.color1.r, duotone.color1.g, duotone.color1.b),
        DUOTONE_COLOR1_RGB
    );
    assert_eq!(
        (duotone.color2.r, duotone.color2.g, duotone.color2.b),
        DUOTONE_COLOR2_RGB
    );
}

/// The full end-to-end raster check -- the one that would have caught the
/// original bug. Renders slide1 and samples two background-only pixels,
/// each chosen because the *source* image is unambiguous there:
///
/// - device px (2, 2): the source image's own black field (its top-left
///   corner). Must now paint the duotone's own **first** endpoint, not
///   the near-black the raw JPEG carries.
/// - device px (600, 400): inside the source image's own white
///   folded-corner page shape (source ~(30, 35) of 64x64, comfortably
///   inside it). Must now paint the duotone's own **second** endpoint,
///   not white.
///
/// Both points are background-only: this fixture's own slide1 shapes
/// (confirmed by direct inspection of `ppt/slides/slide1.xml` and by the
/// rendered image) are the "Test" text runs around x=240..280, y=150..310
/// and a red rectangle at x=1100..1170, y=0..125 -- neither sample lands
/// on either.
///
/// A small per-channel tolerance absorbs the source JPEG's own lossy
/// coding (its "black" and "white" regions are not exactly 0/255, so
/// their BT.601 luma lands near, not exactly at, the ramp's endpoints).
/// The tolerance is far tighter than the distance to the un-recolored
/// values this test exists to reject.
#[test]
fn real_world_lo_sd_tdf123684_renders_the_duotone_recolored_background_not_the_raw_jpeg() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_tdf123684.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (1280, 720));

    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let close = |got: [u8; 4], want: (u8, u8, u8), tol: i32| -> bool {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
        d(got[0], want.0) <= tol && d(got[1], want.1) <= tol && d(got[2], want.2) <= tol
    };

    let dark = at(2, 2);
    assert!(
        close(dark, DUOTONE_COLOR1_RGB, 6),
        "device px (2,2) sits over the source image's own black field, so a:duotone \
         must recolor it to the first endpoint {DUOTONE_COLOR1_RGB:?} -- got {dark:?}. \
         An un-recolored render paints the raw JPEG's own near-black here instead, \
         which is the exact bug this test pins."
    );
    assert!(
        dark[0] + dark[1] + dark[2] > 0,
        "the recolored dark field must not be pure black -- that is what the raw, \
         un-recolored JPEG paints; got {dark:?}"
    );

    let light = at(600, 400);
    assert!(
        close(light, DUOTONE_COLOR2_RGB, 6),
        "device px (600,400) sits inside the source image's own white folded-corner \
         page shape, so a:duotone must recolor it to the second endpoint \
         {DUOTONE_COLOR2_RGB:?} -- got {light:?}. An un-recolored render paints plain \
         white here instead."
    );
    assert_ne!(
        [light[0], light[1], light[2]],
        [255, 255, 255],
        "the recolored highlight must no longer be plain white -- that is what the \
         raw, un-recolored JPEG paints"
    );
}

/// `Test_Examples/pptx/lo_sd_n821567.pptx` slide1's own `a:stretch/
/// a:fillRect` destination-rect inset -- root-caused by rendering this
/// exact slide through both this engine's own CLI and a real PowerPoint
/// COM-automation export and diffing the pixels (a 43% whole-slide pixel
/// diff before this fix): the slide's own `p:spTree` is entirely empty
/// (no shapes at all), so its whole visible content *is* this one
/// background image. Its own raw XML (confirmed by direct inspection,
/// not assumed): `<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1">
/// <a:blip r:embed="rId2"><a:lum/></a:blip><a:srcRect/><a:stretch>
/// <a:fillRect t="10000" b="10000"/></a:stretch></a:blipFill>
/// <a:effectLst/></p:bgPr></p:bg>` -- `l`/`r` genuinely absent (default
/// `0`), only `t`/`b` authored (10% each). Real PowerPoint insets the
/// image 10% from the slide's own top and bottom edges, leaving the
/// slide's own solid background color (slideMaster1's `p:bgRef idx="1001"`
/// -> `a:schemeClr val="bg1"` -> `p:clrMap bg1="lt1"` -> theme1's own
/// `a:lt1` -> `a:sysClr val="window" lastClr="FFFFFF"`, i.e. plain white)
/// showing through both margins -- this engine, pre-fix, ignored
/// `a:fillRect` entirely and stretched the image edge-to-edge over the
/// full canvas, painting image content in what should be blank margins.
mod lo_sd_n821567_fill_rect_inset {
    use super::{decode_png, test_examples_pptx_or_skip};
    use xenon_core::image::resolve_slide_background_image;
    use xenon_core::render::render_slide_png_with_theme;
    use xenon_core::theme::{ClrMap, ColorScheme};
    use xenon_layout::math::SCALE_FX_ONE;
    use xenon_model::lift::lift_part;
    use xenon_model::package::Package;
    use xenon_opc::container::OpcLimits;
    use xenon_raster::backend::BgFillRect;
    use xenon_xml::guard::XmlLimits;

    /// The resolver-level check: [`resolve_slide_background_image`]'s own
    /// third tuple element must carry the real, authored `10000`/`10000`
    /// vertical inset, with `l`/`r` both defaulting to `0` -- confirming
    /// the new reader actually reaches this real fixture's own XML, not
    /// just a synthetic unit-test fixture.
    #[test]
    fn resolver_reads_the_real_fixtures_own_vertical_only_fill_rect_inset() {
        let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_n821567.pptx") else {
            return;
        };
        let opc_limits = OpcLimits::default();
        let xml_limits = XmlLimits::default();
        let package = Package::open(&pptx_bytes, &opc_limits, &xml_limits).expect("package opens");
        let part_name = "/ppt/slides/slide1.xml";
        let part = package.part(part_name).expect("slide1 part exists");
        let slide_tree = part.xml(&xml_limits).expect("valid slide xml");
        let mut diags = Vec::new();
        lift_part(slide_tree, part_name, &mut diags)
            .expect("lifts without an internal-invariant error")
            .expect("shape-bearing part");

        let (_bytes, tile, fill_rect, _duotone, _alpha) = resolve_slide_background_image(
            slide_tree,
            part_name,
            None,
            None,
            None,
            None,
            None,
            None,
            &package,
            &ClrMap::default(),
            &ColorScheme::default(),
        )
        .expect("the slide's own direct p:bg/p:bgPr/a:blipFill must resolve");

        assert_eq!(
            tile, None,
            "this fixture authors a:stretch, not a:tile -- background_tile must stay None"
        );
        assert_eq!(
            fill_rect,
            BgFillRect {
                l_pct1000: 0,
                t_pct1000: 10_000,
                r_pct1000: 0,
                b_pct1000: 10_000,
            },
            "a:fillRect t=\"10000\" b=\"10000\" with l/r genuinely absent from this \
             fixture's own raw XML"
        );
    }

    /// The full end-to-end raster check: rendering this real slide through
    /// [`render_slide_png_with_theme`] must show the background image
    /// inset from the top and bottom -- blank (solid white) margins above
    /// and below a middle band of real image content, matching real
    /// PowerPoint's own rendering of this fixture and no longer the
    /// pre-fix edge-to-edge full-canvas stretch.
    ///
    /// This slide is `9144000 x 6858000` EMU (4:3, `sldSz type="screen4x3"`)
    /// -> `960 x 720` device px at scale 1.0, so the authored 10% vertical
    /// inset is an exact, round `72` device px on each edge (`720 * 0.10`)
    /// -- no rounding ambiguity at the sample points chosen below.
    #[test]
    fn renders_the_real_slide_with_blank_top_and_bottom_margins_and_image_in_the_middle_band() {
        let Some(pptx_bytes) = test_examples_pptx_or_skip("lo_sd_n821567.pptx") else {
            return;
        };
        let png_bytes =
            render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
                .expect("renders");
        let (width, height, pixels) = decode_png(&png_bytes);
        assert_eq!(
            (width, height),
            (960, 720),
            "4:3 slide at scale 1.0 per its own sldSz (9144000 x 6858000 EMU)"
        );

        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };

        // Top margin: y in [0, 72) device px is outside the inset image
        // rect entirely (10% of 720 = 72). No shape exists on this
        // fixture's own (empty) spTree to paint anything else here, so
        // this pixel can only be the slide's own solid background color
        // -- plain white on this fixture (slideMaster1's own bgRef ->
        // bg1 -> lt1 -> window -> FFFFFF, see this module's own doc
        // comment) -- once the fillRect inset is honored.
        assert_eq!(
            px(480, 10),
            [255, 255, 255, 255],
            "top margin (y=10, inside the authored 10% top inset) must be the slide's \
             own plain white solid background, not the background image stretched \
             edge-to-edge over it"
        );

        // Bottom margin: y in [648, 720) is the mirror case on the other
        // edge (720 - 72 = 648).
        assert_eq!(
            px(480, 710),
            [255, 255, 255, 255],
            "bottom margin (y=710, inside the authored 10% bottom inset) must likewise \
             be plain white, not image content"
        );

        // Inset band: y=360 (the canvas's own vertical center) sits well
        // inside [72, 648), the region the image *should* still stretch
        // into -- must still be real image content (i.e. not the solid
        // white background color), proving this fix insets the image
        // rather than simply hiding it.
        assert_ne!(
            px(480, 360),
            [255, 255, 255, 255],
            "the inset band (y=360, inside the surviving 80% middle strip) must still \
             show the background image's own content, not blank white -- the fillRect \
             inset must shrink the image's destination rect, not delete the image"
        );
    }
}

/// `p:bg/p:bgPr/a:blipFill/a:blip/a:alphaModFix@amt` -- the background
/// image's own **opacity**, a third pixel-level `a:blip` child alongside
/// the `a:duotone` recolor this file already covers.
///
/// `Test_Examples/pptx/poi_bug68703.pptx`'s own `slideMaster1` authors
/// `<a:blip r:embed="rId3"><a:alphaModFix amt="46000"/><a:lum/></a:blip>`
/// on a map of Flanders. PowerPoint washes that map out to 46% over the
/// white canvas; before this read it painted at full strength, 28 to 64
/// per channel darker than PowerPoint's own export across the whole
/// shape of the map.
///
/// Predicted before measuring: `0.46*ours + 0.54*255`, since the layer
/// beneath a `p:bg` blip fill on this deck is the plain white canvas.
/// That prediction reproduces PowerPoint's own exported pixel exactly at
/// every sample below, which is why these assertions are equalities with
/// a 2-unit budget rather than a loose band.
///
/// Every expected triple is read out of PowerPoint's own COM-exported
/// 960x720 PNG of this slide, at the same pixel -- never captured from
/// this engine's own output. The last sample is a control: a point the
/// map does not cover, which must stay pure white whatever the opacity
/// read does.
#[test]
fn real_world_poi_bug68703_slide1_background_blip_paints_at_its_authored_alpha_mod_fix() {
    let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_bug68703.pptx") else {
        return;
    };
    let png_bytes =
        render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
            .expect("renders");
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (960, 720), "4:3 slide at scale 1.0");

    for &(x, y, expected, label) in &[
        (200u32, 420u32, [232u8, 239, 230], "pale map body (was 28 off)"),
        (700, 500, [200, 218, 198], "dark map body (was 64 off)"),
        (880, 420, [215, 228, 213], "mid map body (was 47 off)"),
        (60, 350, [255, 255, 255], "control: off-map canvas, white either way"),
    ] {
        let i = ((y * width + x) * 4) as usize;
        let got = [pixels[i], pixels[i + 1], pixels[i + 2]];
        let worst = (0..3)
            .map(|c| (i32::from(got[c]) - i32::from(expected[c])).abs())
            .max()
            .expect("three channels");
        assert!(
            worst <= 2,
            "({x}, {y}) {label}: PowerPoint's own export reads {expected:?} there; this \
             render reads {got:?}, off by {worst}. A value far darker than expected \
             means p:bg/p:bgPr/a:blipFill/a:blip/a:alphaModFix was dropped between \
             theme::bg_blip_fill_alpha_mod_fix and image::apply_alpha_mod_fix"
        );
    }
}

/// `Test_Examples/pptx/poi_aptia.pptx`'s own `a:stretch/a:fillRect` with
/// **negative** sides -- the outset counterpart to
/// [`lo_sd_n821567_fill_rect_inset`] above, and the case this engine
/// previously got wrong in the opposite direction. Root-caused by
/// rendering slide 3 through both this engine's own CLI and a real
/// PowerPoint COM-automation export and diffing the pixels.
///
/// This deck authors `<a:stretch><a:fillRect t="-1000" b="-1000"/>
/// </a:stretch>` on the background `a:blipFill` of its `slideMaster1.xml`,
/// its `slideLayout2.xml` (the one slide 3 uses), `slideLayout5`/`6` and
/// `slide7.xml` -- a 1% *outset* on each of the top and bottom edges, so
/// the image is drawn 102% of the canvas tall, starting 1% above it, and
/// the overhang clips. A previous revision clamped every negative side to
/// `0` on the stated assumption that real files never author one, which
/// silently degraded this to a plain edge-to-edge stretch and shifted the
/// whole background image up.
///
/// The visible consequence, and what this test pins: the background
/// JPEG's own orange footer stripe. It occupies rows `1000..=1035` of that
/// image's own `1502x1127` pixels, so on this `960x720` canvas the
/// clamped stretch put it at y `638.9..661.9` (`f * 720`), where
/// PowerPoint puts it at y `644.4..667.9`
/// (`-0.01 * 720 + f * 720 * 1.02`). Measured against the COM export:
/// PowerPoint's stripe spans rows 644..=667 at x=480, this engine's now
/// spans 644..=666, and before the fix it spanned 639..=660.
mod poi_aptia_negative_fill_rect_outset {
    use super::{decode_png, test_examples_pptx_or_skip};
    use xenon_core::render::render_slide_png_with_theme;
    use xenon_layout::math::SCALE_FX_ONE;

    /// The background stripe's own orange, `~(246, 134, 32)` in both the
    /// PowerPoint export and this engine's render. Compared with a
    /// per-channel tolerance because the source is a *JPEG* -- its decoded
    /// values differ slightly row to row, and the outset resamples it.
    fn is_stripe_orange(px: [u8; 4]) -> bool {
        let near = |v: u8, want: i32, tol: i32| (i32::from(v) - want).abs() <= tol;
        near(px[0], 246, 25) && near(px[1], 134, 30) && near(px[2], 32, 40)
    }

    /// Two rows discriminate the outset from the clamped stretch, both
    /// sampled at x=480 (the canvas's own horizontal centre, far from the
    /// slide-number and footer text at either end, so only the background
    /// image can paint them):
    ///
    /// * **y=640** is *inside* the clamped stripe (639..=660) but *above*
    ///   the true one (644..=667). PowerPoint paints near-white here; the
    ///   pre-fix engine painted it orange.
    /// * **y=665** is the mirror: inside the true stripe, below the
    ///   clamped one. PowerPoint paints it orange; the pre-fix engine
    ///   painted it white.
    ///
    /// A regression in either direction therefore fails a named assertion
    /// rather than merely moving a metric.
    #[test]
    fn renders_the_footer_stripe_at_the_outset_position_not_the_clamped_one() {
        let Some(pptx_bytes) = test_examples_pptx_or_skip("poi_aptia.pptx") else {
            return;
        };
        let png_bytes =
            render_slide_png_with_theme(&pptx_bytes, "/ppt/slides/slide3.xml", SCALE_FX_ONE)
                .expect("renders");
        let (width, height, pixels) = decode_png(&png_bytes);
        assert_eq!(
            (width, height),
            (960, 720),
            "4:3 slide at scale 1.0 per its own sldSz (9144000 x 6858000 EMU)"
        );
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };

        assert!(
            !is_stripe_orange(px(480, 640)),
            "y=640 is above the outset stripe (PowerPoint starts it at 644) and must \
             NOT be orange -- painting it orange is the clamped-to-zero stretch, which \
             puts the whole background image ~6px too high; got {:?}",
            px(480, 640)
        );
        assert!(
            is_stripe_orange(px(480, 665)),
            "y=665 is inside the outset stripe (PowerPoint spans 644..=667) and must be \
             the background image's own orange footer stripe -- the clamped-to-zero \
             stretch ended it at 660 and left this row blank; got {:?}",
            px(480, 665)
        );
    }
}
