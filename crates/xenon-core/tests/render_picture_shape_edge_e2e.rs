//! Real-file pin for a picture fill in a shape that is not a rectangle: PowerPoint rasterises the shape's edge like any fill (`xenon_raster::gdip`), the picture shows through its coverage.
//!
//! `Test_Examples/pptx/lo_sd_crop-to-shape.pptx` slide 1 crops pictures to an ellipse and other shapes. Against PowerPoint's own export (`PPTX_PNG's/lo_sd_crop-to-shape/slide1.png`) the engine's slide was
//! 347 units off (`sum |engine - export| / 765`) and is 51 with the sampler: 2,182 pixels more than 24 off before, 51 after. The pixels below are gray edge pixels where the picture was cut by `tiny_skia`'s
//! coverage 50 to 190 levels from PowerPoint's.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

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
fn real_world_crop_to_shape_picture_edges_take_powerpoints_sampled_coverage() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_crop-to-shape.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (1280, 720));
    assert_pixel(
        &img,
        145,
        92,
        [143, 143, 143],
        "an edge of the cropped picture",
    );
    assert_pixel(
        &img,
        81,
        138,
        [183, 183, 183],
        "an edge of the cropped picture",
    );
    assert_pixel(&img, 0, 291, [80, 80, 80], "an edge of the cropped picture");
    assert_pixel(
        &img,
        1014,
        412,
        [64, 64, 64],
        "an edge of the cropped picture",
    );
    assert_pixel(
        &img,
        712,
        575,
        [127, 127, 127],
        "an edge of the cropped picture",
    );
}
