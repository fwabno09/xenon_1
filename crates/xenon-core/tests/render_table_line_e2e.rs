//! Real-file pin for where PowerPoint puts a table's border lines: both edges of a horizontal line go up to the next quarter pixel.
//!
//! `Test_Examples/pptx/poi_present1.pptx` slide 1 is a one-row table in `Medium Style 2 - Accent 1` at y = 146.667 px, 38.94 px tall: a 1 pt (drawn 1 px) white
//! border along its top edge (146.167 to 147.167 exactly) and the style's 3 pt (4 px) white header separator under it (183.6 to 187.6 exactly). PowerPoint's export
//! (`PPTX_PNG's/poi_present1/slide1.png`) paints the first from 146.25 and the second from 183.75, so the blue's top row 147 and bottom row 183 each carry a quarter of
//! white over the fill: `(123, 161, 206)`. The engine painted both on their exact edges: row 147 `(107, 149, 199)` and row 183 `(167, 192, 222)`.
//! `tools/ppt-calibration/gen_table_line_decks.py` measures the rule on 48 tables and six line widths.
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

fn near(got: [u8; 3], want: [u8; 3], tol: u8) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= tol)
}

#[test]
fn real_world_poi_present1_table_edges_carry_a_quarter_of_white_where_powerpoints_do() {
    let Some(bytes) = test_examples_pptx_or_skip("poi_present1.pptx") else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    let quarter = [123, 161, 206];
    let top = rgb(&img, 500, 147);
    let bottom = rgb(&img, 500, 183);
    assert!(
        near(top, quarter, 3),
        "row 147: PowerPoint has a quarter of white over the blue {quarter:?}, the engine {top:?}"
    );
    assert!(
        near(bottom, quarter, 3),
        "row 183: PowerPoint has a quarter of white over the blue {quarter:?}, the engine {bottom:?}"
    );
    // the vertical border (1 px, 160.0 exactly) is half white over the fill and was already right
    assert!(
        near(rgb(&img, 160, 165), [167, 192, 222], 2),
        "the left border column stays half white, got {:?}",
        rgb(&img, 160, 165)
    );
}
