//! Real-file pixel pins for **the 3 pt line under a table's header row**.
//!
//! `Test_Examples/pptx/poi_present1.pptx` slide 1 is a one-row table in `Medium Style 2 - Accent 1` (the default PowerPoint table style) with the
//! header flag on: a blue (`4F81BD`) cell, 38.93 px tall (`370840` EMU) from `y = 146.67`. That style draws every line white at 1 pt except the
//! one under its header row, which `a:firstRow` authors at 38100 EMU (3 pt): in PowerPoint's own export the cell's blue ends at `y = 183.75`,
//! below the 184.93 a 1 pt line leaves, because 4 pixels of pure white are centred on the cell's bottom edge. This engine read the style's border
//! COLOURS and dropped their widths, so every grid line was the 1 pt default and the blue ran on to `y = 185.07`.
//!
//! The pins are **read from that export** (`PPTX_PNG's/.../slide1.png`, 960 x 720), down the column `x = 600`: the blue's last full rows, the
//! partial row at its end and the white that follows.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::render::{render_slide_png_with_theme, slide_part_names};
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const DECK: &str = "poi_present1.pptx";

/// `Test_Examples/pptx/{name}`, or `None` with a loud `SKIPPED` line on a machine without the (untracked, not-rights-cleared) local corpus --
/// the same helper `render_e2e.rs` carries, copied because integration-test files are separate crates.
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

fn px(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.0 + x) * 4) as usize;
    [img.2[i], img.2[i + 1], img.2[i + 2]]
}

/// `(y, the export's RGB at x = 600, tolerance)`. The partial row at the blue's end is looser: the engine's row boundary is a fraction of a pixel
/// off PowerPoint's (the white starts 0.25 px higher in the export than in the render), the pins after it are what the change moves.
const COLUMN: [(u32, [u8; 3], u8); 10] = [
    (146, [255, 255, 255], 3),
    (147, [123, 161, 206], 24),
    (148, [79, 129, 189], 3),
    (165, [79, 129, 189], 3),
    (181, [79, 129, 189], 3),
    (182, [79, 129, 189], 3),
    (183, [123, 161, 206], 50),
    (184, [255, 255, 255], 3),
    (185, [255, 255, 255], 3),
    (186, [255, 255, 255], 3),
];

/// The header cell's blue ends where PowerPoint's does: the 3 pt white line under the header row is 4 px, not 1.
#[test]
fn real_world_header_rows_three_point_separator_is_four_pixels_of_white() {
    let Some(bytes) = test_examples_pptx_or_skip(DECK) else {
        return;
    };
    let img = render_slide(&bytes, "slide1.xml");
    assert_eq!((img.0, img.1), (960, 720));
    for (y, want, tol) in COLUMN {
        let got = px(&img, 600, y);
        for c in 0..3 {
            assert!(
                got[c].abs_diff(want[c]) <= tol,
                "(600, {y}) is {got:?}, PowerPoint's export has {want:?}"
            );
        }
    }
}
