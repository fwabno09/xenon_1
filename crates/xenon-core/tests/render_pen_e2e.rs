//! Real-file pin for PowerPoint's pen: an unturned shape's outline is a whole-pixel pen centred on pixel centres when it is odd, a one-pixel pen is a thin line, and the outline is rasterised as a polygon on the
//! 8 x 4 sample grid (`xenon_raster::gdip`).
//!
//! `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 6 is a gallery of presets (donut, frame, no-smoking, ...) with 1 and 2 px outlines. Against PowerPoint's own export
//! (`PPTX_PNG's/lo_sd_tdf114848_s6/slide1.png`) the engine's slide was 4,518 units off (`sum |engine - export| / 765`) and is 665 with the pen model: its outlines sat a pixel from PowerPoint's (a 1 pt pen
//! drawn centred on the edge, rounded to a pixel, anti-aliased by `tiny_skia`'s coverage). The pixels below are ones where the old engine was 60 to 190 off.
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
fn real_world_tdf114848_slide6_outlines_sit_where_powerpoints_pen_puts_them() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_tdf114848.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide6.xml");
    assert_eq!((img.0, img.1), (960, 720));
    // pixels PowerPoint leaves almost white where the engine painted an outline, and the other way round
    assert_pixel(&img, 100, 43, [246, 248, 243], "an outline's neighbour");
    assert_pixel(&img, 546, 239, [245, 243, 246], "an outline's neighbour");
    assert_pixel(&img, 520, 265, [235, 232, 238], "an outline's neighbour");
    assert_pixel(&img, 523, 371, [97, 77, 122], "an outline pixel");
    assert_pixel(&img, 335, 580, [243, 245, 248], "an outline's neighbour");
    assert_pixel(&img, 513, 650, [72, 72, 72], "an outline pixel");
}
