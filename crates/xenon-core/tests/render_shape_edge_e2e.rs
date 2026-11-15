//! Real-file pin for how PowerPoint draws the edge of a filled shape that is not on the pixel grid: a flattened polygon, its vertices rounded to GDI+'s 1/16-pixel fixed point, counted on an
//! 8 x 4 grid of point samples (`xenon_raster::gdip`).
//!
//! `Test_Examples/google_slides/gslides_003_shape_gallery_5sl.pptx` slide 1 is a gallery of preset shapes, some of them turned. Against PowerPoint's own export
//! (`PPTX_PNG's/gslides_003_shape_gallery_5sl/slide1.png`) the engine's slide was 41.8 units off (`sum |engine - export| / 255 / 3`), and is 6.8 with the sampler. The pixels below are
//! ones where the engine drew a rotated or curved edge as an area-covered smooth one: a diamond turned 45 degrees (an upright square whose edges are 0.87 / 0.87 / 0.25 / 0.5 covered, not
//! full), and the curved edges of its neighbours.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

fn test_examples_gslides_or_skip(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Test_Examples")
        .join("google_slides")
        .join(name);
    if !path.exists() {
        println!(
            "SKIPPED: Test_Examples/google_slides/{name} not present (ad hoc, untracked, \
             not-rights-cleared local corpus -- see Test_Examples/README.md)"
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
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn render_slide(bytes: &[u8], slide_file: &str) -> (u32, u32, Vec<u8>) {
    let package =
        Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    let names = slide_part_names(&package);
    let slide = names
        .iter()
        .find(|n| n.ends_with(slide_file))
        .unwrap_or_else(|| panic!("{slide_file} present in {names:?}"));
    let png = render_slide_png_with_theme(bytes, slide, SCALE_FX_ONE).expect("renders");
    decode_png(&png)
}

fn rgb(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.0 + x) * 4) as usize;
    [img.2[i], img.2[i + 1], img.2[i + 2]]
}

fn assert_pixel(img: &(u32, u32, Vec<u8>), x: u32, y: u32, want: [u8; 3], what: &str) {
    let got = rgb(img, x, y);
    assert!(
        got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 2),
        "{what} at ({x}, {y}): PowerPoint has {want:?}, the engine {got:?}"
    );
}

#[test]
fn real_world_shape_gallery_slanted_and_curved_edges_take_powerpoints_sampled_coverage() {
    let Some(bytes) = test_examples_gslides_or_skip("gslides_003_shape_gallery_5sl.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (1280, 720));
    // the diamond turned 45 degrees: an upright square whose left and right columns are 28/32 covered, its top row 8/32 and its bottom row 16/32 (the old engine had both columns full: 54, 51, 204)
    assert_pixel(&img, 665, 350, [79, 77, 211], "the diamond's left column");
    assert_pixel(&img, 783, 350, [79, 77, 211], "the diamond's right column");
    assert_pixel(&img, 700, 297, [205, 204, 242], "the diamond's top row");
    assert_pixel(&img, 700, 416, [154, 153, 229], "the diamond's bottom row");
    assert_pixel(&img, 700, 350, [54, 51, 204], "the diamond's inside");
    // curved and slanted edges of the neighbouring shapes
    assert_pixel(&img, 265, 38, [191, 236, 178], "an edge");
    assert_pixel(&img, 229, 161, [159, 227, 141], "an edge");
    assert_pixel(&img, 365, 222, [169, 229, 153], "an edge");
}
