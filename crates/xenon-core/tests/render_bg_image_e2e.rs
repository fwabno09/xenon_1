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

    let (resolved, _tile) = resolve_slide_background_image(
        slide_tree,
        part_name,
        None,
        None,
        None,
        None,
        &package,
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
    let (w, h, _) = decode_png(&resolved);
    assert_eq!((w, h), (128, 128));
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
    let scene = resolve_slide_scene_with_theme(&pptx_bytes, "/ppt/slides/slide1.xml")
        .expect("resolves");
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
    assert_eq!((width, height), (960, 720), "4:3 slide at scale 1.0 per its own sldSz");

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
