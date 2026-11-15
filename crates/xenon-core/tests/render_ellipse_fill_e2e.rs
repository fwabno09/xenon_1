//! Real-file pin for where PowerPoint's filled ellipse sits inside its whole-pixel box: the top-left is pulled in.
//!
//! `Test_Examples/pptx/lo_sd_slide-section-test.pptx` slide 13 carries four 13.6 px dots (a light fill, red 229, no outline) whose snapped boxes are 14 px square. PowerPoint's
//! export (`PPTX_PNG's/lo_sd_slide-section-test_s13/slide1.png`) puts the third dot's top extreme (column 544, row 385) at 234, i.e. 0.81 covered, and its left extreme (column
//! 538, row 391) at 234 too; the engine painted both fully covered (229). `tools/ppt-calibration/gen_ellipse_edge_decks.py` measures the rule on 48 discs: the left edge is
//! 0.125 px in and the top 0.22, the right and bottom edges the snapped box's own.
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

fn red(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> u8 {
    img.2[((y * img.0 + x) * 4) as usize]
}

#[test]
fn real_world_lo_sd_section_test_s13_dot_is_a_little_less_covered_at_its_top_and_left_extremes() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_sd_slide-section-test.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide13.xml");
    assert_eq!((img.0, img.1), (1058, 595));
    let top = red(&img, 544, 385);
    let left = red(&img, 538, 391);
    assert!(
        top.abs_diff(234) <= 3,
        "the dot's top extreme (544, 385): PowerPoint has 234 (0.81 covered), the engine {top} (229 is fully covered)"
    );
    assert!(
        left.abs_diff(234) <= 3,
        "the dot's left extreme (538, 391): PowerPoint has 234, the engine {left}"
    );
    // the right and bottom extremes are the snapped box's: fully covered, as in the export (230 / 231)
    assert!(red(&img, 551, 391).abs_diff(230) <= 2, "right extreme");
    assert!(red(&img, 544, 398).abs_diff(230) <= 2, "bottom extreme");
}
