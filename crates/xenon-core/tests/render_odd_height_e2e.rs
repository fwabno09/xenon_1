//! Real-file pin for where PowerPoint puts a shape's edges when the slide's height is not a whole number of pixels and its export rounds it UP.
//!
//! `Test_Examples/pptx/lo_oox_tdf144742_funnel.pptx` is 8,640,763 x 5,759,450 EMU, 907.17 x 604.67 px; PowerPoint exports it at 907 x 605. In that export every
//! filled shape's edges sit a quarter pixel (a half, further down the slide) BELOW the whole pixel they snap to: the funnel's apex row 113 is 0.75 covered where
//! the engine's was fully covered, and its bottom edge, snapped to 491, has half of row 491 where the engine's has none. `tools/ppt-calibration/gen_odd_scan_decks.py`
//! scans rects down a slide of that size and of 1058 x 794 (793.67 px) and finds the same staircase in both: `0.25 * (1 + floor(y / 340))` on every edge, x untouched,
//! and nothing at all when the export rounds the height down (1058 x 595).
//!
//! The expected values are **read from PowerPoint's export** of the funnel slide (`PPTX_PNG's/lo_oox_tdf144742_funnel/slide1.png`): in the column through the blue
//! funnel's centre (x = 226) the red channel gives the ink's coverage: row 113 0.75, row 114 on 1.0; the bottom edge row 490 1.0, row 491 0.5.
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

/// The blue funnel's ink coverage in row `y` over the three columns around x = 226: `1 - red / 255` (blue 0000FF on white).
fn blue_coverage(img: &(u32, u32, Vec<u8>), y: u32) -> f32 {
    let (w, _, px) = img;
    let mut sum = 0.0;
    for x in 225..=227 {
        let i = ((y * w + x) * 4) as usize;
        sum += 1.0 - f32::from(px[i]) / 255.0;
    }
    sum / 3.0
}

#[test]
fn real_world_lo_oox_funnel_edges_sit_a_quarter_pixel_below_their_whole_pixel_top_and_half_below_the_bottom() {
    let Some(bytes) = test_examples_pptx_or_skip("lo_oox_tdf144742_funnel.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (907, 605));
    let (top, below_top) = (blue_coverage(&img, 113), blue_coverage(&img, 114));
    let (above_bottom, bottom) = (blue_coverage(&img, 490), blue_coverage(&img, 491));
    assert!(
        (top - 0.75).abs() <= 0.12 && below_top >= 0.95,
        "the export covers row 113 by 0.75 and row 114 fully, got {top:.2} and {below_top:.2}"
    );
    assert!(
        above_bottom >= 0.95 && (bottom - 0.5).abs() <= 0.15,
        "the export covers row 490 fully and row 491 by 0.5, got {above_bottom:.2} and {bottom:.2}"
    );
}
